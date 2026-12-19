use crate::suwayomi::types::{InstallProgress, InstalledInfo, ReleaseInfo};
use crate::transaction;
use crate::{Result, SourceError};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tracing::warn;

const REPO_API: &str = "https://api.github.com/repos/Suwayomi/Suwayomi-Server/releases";

#[derive(Clone)]
pub struct SuwayomiInstaller {
    root: PathBuf,
    http: reqwest::Client,
}

impl SuwayomiInstaller {
    pub fn new(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root)?;
        // Uses reqwest's default rustls + aws-lc-rs TLS stack with `prefer-post-quantum`
        // enabled so outbound HTTPS offers X25519MLKEM768 first (do not override CryptoProvider).
        let http = reqwest::Client::builder().user_agent("Thasia").build()?;
        Ok(Self { root, http })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("suwayomi-bin")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("suwayomi-data")
    }

    pub fn launcher_path(&self) -> PathBuf {
        self.jar_path()
    }

    pub fn java_path(&self) -> PathBuf {
        let name = if cfg!(windows) { "java.exe" } else { "java" };
        self.bin_dir()
            .join("Suwayomi-Server")
            .join("jre")
            .join("bin")
            .join(name)
    }

    pub fn jar_path(&self) -> PathBuf {
        self.bin_dir()
            .join("Suwayomi-Server")
            .join("bin")
            .join("Suwayomi-Server.jar")
    }

    pub fn server_dir(&self) -> PathBuf {
        self.bin_dir().join("Suwayomi-Server")
    }

    pub async fn latest_release(&self) -> Result<ReleaseInfo> {
        self.release("latest").await
    }

    pub async fn release_for_version(&self, version: &str) -> Result<ReleaseInfo> {
        self.release(&format!("tags/{version}")).await
    }

    pub async fn installed_info(&self) -> Result<Option<InstalledInfo>> {
        let Some(version) = self.installed_version().await else {
            return Ok(None);
        };
        let size = dir_size(self.bin_dir()).await.unwrap_or_else(|error| {
            warn!(%error, "could not calculate Suwayomi installation size");
            0
        });
        Ok(Some(InstalledInfo { version, size }))
    }

    pub async fn installed_version(&self) -> Option<String> {
        let version_path = self.bin_dir().join("VERSION");
        let version = tokio::fs::read_to_string(&version_path)
            .await
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;
        // Use async try_exists to avoid blocking the runtime thread.
        let launcher_present = tokio::fs::try_exists(self.launcher_path())
            .await
            .unwrap_or_else(|error| {
                warn!(%error, "could not inspect the Suwayomi launcher");
                false
            });
        launcher_present.then_some(version)
    }

    #[tracing::instrument(skip(self, progress))]
    pub async fn install(
        &self,
        version: &str,
        progress: mpsc::Sender<InstallProgress>,
    ) -> Result<()> {
        let release = if version == "latest" {
            self.latest_release().await?
        } else {
            self.release_for_version(version).await?
        };

        tracing::info!(
            release = %release.version,
            asset = %release.asset_name,
            "downloading Suwayomi-Server"
        );
        tokio::fs::create_dir_all(&self.root).await?;
        let temp = transaction::staging_dir(&self.root, ".suwayomi-install-").await?;
        let archive_path = temp.path().join(&release.asset_name);
        self.download_asset(&release, &archive_path, progress.clone())
            .await?;

        let _ = progress.send(InstallProgress::Verifying).await;
        self.verify_checksum(&release, &archive_path).await?;

        let _ = progress.send(InstallProgress::Extracting).await;
        let extracted = temp.path().join("extract");
        let normalized = temp.path().join("normalized");
        tokio::fs::create_dir_all(&extracted).await?;
        extract_archive(&archive_path, &extracted, &release.asset_name).await?;
        let server_root = find_server_root(&extracted).await?;
        tokio::fs::create_dir_all(&normalized).await?;
        tokio::fs::rename(server_root, normalized.join("Suwayomi-Server")).await?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let java_path = normalized
                .join("Suwayomi-Server")
                .join("jre")
                .join("bin")
                .join("java");
            if tokio::fs::try_exists(&java_path).await? {
                let mut perms = tokio::fs::metadata(&java_path).await?.permissions();
                perms.set_mode(perms.mode() | 0o755);
                tokio::fs::set_permissions(java_path, perms).await?;
            }
        }

        tokio::fs::write(normalized.join("VERSION"), &release.version).await?;
        transaction::replace_directory(
            &normalized,
            &self.bin_dir(),
            ".suwayomi-backup-",
            "Suwayomi update",
        )
        .await?;
        tracing::info!(version = %release.version, "Suwayomi-Server installed");
        let _ = progress
            .send(InstallProgress::Complete {
                version: release.version,
            })
            .await;
        Ok(())
    }

    pub async fn uninstall(&self) -> Result<()> {
        let dir = self.bin_dir();
        if tokio::fs::try_exists(&dir).await? {
            tokio::fs::remove_dir_all(dir).await?;
        }
        Ok(())
    }

    pub async fn reset_data(&self) -> Result<()> {
        let dir = self.data_dir();
        if tokio::fs::try_exists(&dir).await? {
            tokio::fs::remove_dir_all(&dir).await?;
        }
        tokio::fs::create_dir_all(dir).await?;
        Ok(())
    }

    async fn release(&self, suffix: &str) -> Result<ReleaseInfo> {
        let url = format!("{REPO_API}/{suffix}");
        let release: GithubRelease = self
            .http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let suffix = asset_suffix()?;
        let asset = release
            .assets
            .iter()
            .find(|asset| asset.name.ends_with(suffix))
            .ok_or_else(|| {
                SourceError::suwayomi(format!("No Suwayomi release asset for {suffix}"))
            })?;
        let checksum_url = release
            .assets
            .iter()
            .find(|asset| asset.name.eq_ignore_ascii_case("Checksums.sha256"))
            .map(|asset| asset.browser_download_url.clone());

        Ok(ReleaseInfo {
            version: release.tag_name,
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            checksum_url,
            size: asset.size,
        })
    }

    async fn download_asset(
        &self,
        release: &ReleaseInfo,
        archive_path: &Path,
        progress: mpsc::Sender<InstallProgress>,
    ) -> Result<()> {
        let response = self
            .http
            .get(&release.download_url)
            .send()
            .await?
            .error_for_status()?;
        let total = Some(response.content_length().unwrap_or(release.size));
        let mut stream = response.bytes_stream();
        let mut file = tokio::fs::File::create(archive_path).await?;
        let mut downloaded = 0u64;

        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            file.write_all(&chunk).await?;
            downloaded += chunk.len() as u64;
            let _ = progress
                .send(InstallProgress::Downloading {
                    bytes: downloaded,
                    total,
                })
                .await;
        }
        file.flush().await?;
        Ok(())
    }

    async fn verify_checksum(&self, release: &ReleaseInfo, archive_path: &Path) -> Result<()> {
        let Some(url) = &release.checksum_url else {
            return Ok(());
        };
        let checksums = self
            .http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let expected = checksums
            .lines()
            .find(|line| line.contains(&release.asset_name))
            .and_then(|line| line.split_whitespace().next())
            .ok_or_else(|| SourceError::suwayomi("Checksum for Suwayomi asset not found"))?
            .to_string();

        // Stream the archive through the hasher in 64 KB chunks instead of
        // loading the entire ~330 MB file into heap memory at once.
        let archive_path = archive_path.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || -> Result<String> {
            use std::io::Read;
            let file = std::fs::File::open(&archive_path)?;
            let mut reader = std::io::BufReader::new(file);
            let mut hasher = Sha256::new();
            let mut buf = [0u8; 65536];
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(hasher
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect())
        })
        .await??;

        if actual != expected {
            return Err(SourceError::suwayomi("Suwayomi checksum mismatch"));
        }
        Ok(())
    }
}

#[derive(Debug, serde::Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, serde::Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

fn asset_suffix() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("-windows-x64.zip"),
        ("macos", "x86_64") => Ok("-macOS-x64.tar.gz"),
        ("macos", "aarch64") => Ok("-macOS-arm64.tar.gz"),
        ("linux", "x86_64") => Ok("-linux-x64.tar.gz"),
        (os, arch) => Err(SourceError::suwayomi(format!(
            "Suwayomi does not publish a bundled release for {os}/{arch}"
        ))),
    }
}

async fn extract_archive(archive: &Path, destination: &Path, name: &str) -> Result<()> {
    let archive = archive.to_path_buf();
    let destination = destination.to_path_buf();
    let name = name.to_string();
    tokio::task::spawn_blocking(move || -> Result<()> {
        let file = std::fs::File::open(&archive)?;
        if name.ends_with(".zip") {
            let mut zip = zip::ZipArchive::new(file)
                .map_err(|e| SourceError::suwayomi(format!("Failed to open Suwayomi zip: {e}")))?;
            zip.extract(&destination).map_err(|e| {
                SourceError::suwayomi(format!("Failed to extract Suwayomi zip: {e}"))
            })?;
        } else {
            let gz = flate2::read::GzDecoder::new(file);
            let mut tar = tar::Archive::new(gz);
            tar.unpack(&destination).map_err(|e| {
                SourceError::suwayomi(format!("Failed to extract Suwayomi archive: {e}"))
            })?;
        }
        Ok(())
    })
    .await?
}

async fn find_server_root(extracted: &Path) -> Result<PathBuf> {
    let extracted = extracted.to_path_buf();
    tokio::task::spawn_blocking(move || {
        for entry in walkdir::WalkDir::new(&extracted) {
            let entry = entry?;
            if entry.file_type().is_file()
                && entry.file_name() == "Suwayomi-Server.jar"
                && let Some(root) = jar_root(entry.path())
            {
                return Ok(root);
            }
        }
        Err(SourceError::suwayomi(
            "Extracted Suwayomi archive did not contain bin/Suwayomi-Server.jar",
        ))
    })
    .await?
}

fn jar_root(path: &Path) -> Option<PathBuf> {
    let bin_dir = path.parent()?;
    if bin_dir.file_name().and_then(|name| name.to_str()) != Some("bin") {
        return None;
    }
    bin_dir.parent().map(Path::to_path_buf)
}

async fn dir_size(path: PathBuf) -> std::io::Result<u64> {
    tokio::task::spawn_blocking(move || {
        let mut total = 0;
        // WalkDir silently yields no entries when the path is absent, so
        // the pre-existence check (TOCTOU) is unnecessary.
        for entry in walkdir::WalkDir::new(&path) {
            let entry = entry.map_err(std::io::Error::other)?;
            if entry.file_type().is_file() {
                total += entry.metadata()?.len();
            }
        }
        Ok(total)
    })
    .await
    .map_err(std::io::Error::other)?
}

#[cfg(test)]
mod tests {
    use rustls::NamedGroup;
    use rustls::crypto::aws_lc_rs;
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;

    // Self-signed ECDSA P-256 test fixture for localhost / 127.0.0.1 (valid 2026–2126).
    const TEST_CERT_PEM: &[u8] = b"\
-----BEGIN CERTIFICATE-----\n\
MIIBejCCASCgAwIBAgIUU8ySBtBLRNfGM0Glsgy9SzUDRDYwCgYIKoZIzj0EAwIw\n\
FDESMBAGA1UEAwwJbG9jYWxob3N0MCAXDTI2MTIxODE1MTYzOVoYDzIxMjYxMTI0\n\
MTUxNjM5WjAUMRIwEAYDVQQDDAlsb2NhbGhvc3QwWTATBgcqhkjOPQIBBggqhkjO\n\
PQMBBwNCAASjBrg0MgeyAtX669SFvv/R/6R8V4nRwnKg2v+VWu1jzlhqspT60ro/\n\
WECz+g9qW3tjBuR8ELHF0gf0X//uzocRo04wTDAdBgNVHQ4EFgQU4N9OaHD5+izd\n\
76b4oRUoQpDZf/EwDwYDVR0TAQH/BAUwAwEB/zAaBgNVHREEEzARgglsb2NhbGhv\n\
c3SHBH8AAAEwCgYIKoZIzj0EAwIDSAAwRQIhAJKMFt6j6nOGITiFn9/rZxHmwEzn\n\
fQSLJwRxTUcfOYzMAiAjw5z8ICyulgtYSpGXuBKB1FQWFbtJ/qwwK3XYIYO53A==\n\
-----END CERTIFICATE-----\n";

    const TEST_KEY_PEM: &[u8] = b"\
-----BEGIN PRIVATE KEY-----\n\
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg9d9Cz5AnW6HM2nV+\n\
BQBcMavOsp/hIuaWJpJvtiYMEvGhRANCAASjBrg0MgeyAtX669SFvv/R/6R8V4nR\n\
wnKg2v+VWu1jzlhqspT60ro/WECz+g9qW3tjBuR8ELHF0gf0X//uzocR\n\
-----END PRIVATE KEY-----\n";

    #[test]
    fn pq_tls_default_provider_offers_x25519mlkem768_first() {
        let provider = aws_lc_rs::default_provider();
        assert_eq!(
            provider.kx_groups.first().map(|g| g.name()),
            Some(NamedGroup::X25519MLKEM768),
            "aws-lc-rs default provider must offer X25519MLKEM768 first (prefer-post-quantum)"
        );
    }

    #[tokio::test]
    async fn pq_tls_reqwest_client_negotiates_x25519mlkem768() {
        let cert = CertificateDer::from_pem_slice(TEST_CERT_PEM).expect("valid test cert");
        let key = PrivateKeyDer::from_pem_slice(TEST_KEY_PEM).expect("valid test key");

        // Server that ONLY accepts hybrid post-quantum X25519MLKEM768.
        let mut pq_only_provider = aws_lc_rs::default_provider();
        pq_only_provider.kx_groups = vec![aws_lc_rs::kx_group::X25519MLKEM768];
        let server_config = rustls::ServerConfig::builder_with_provider(Arc::new(pq_only_provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("tls 1.3 supported")
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .expect("valid server cert/key");

        let acceptor = TlsAcceptor::from(Arc::new(server_config));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");

        let server_task = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.expect("accept");
            let mut tls = acceptor.accept(tcp).await.expect("pq tls handshake");
            let negotiated = tls
                .get_ref()
                .1
                .negotiated_key_exchange_group()
                .map(|g| g.name());
            let mut buf = [0u8; 512];
            let _ = tls.read(&mut buf).await;
            let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
            tls.write_all(response).await.expect("write response");
            let _ = tls.shutdown().await;
            negotiated
        });

        // Self-signed loopback cert: skip CA verification in this test so we exercise
        // reqwest's default rustls + aws-lc-rs key-exchange negotiation across OSes.
        let client = reqwest::Client::builder()
            .user_agent("Thasia")
            .danger_accept_invalid_certs(true)
            .build()
            .expect("build reqwest client");

        let resp = client
            .get(format!("https://127.0.0.1:{}/", addr.port()))
            .send()
            .await
            .expect("reqwest client must connect to X25519MLKEM768-only server");
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        assert_eq!(resp.text().await.expect("body"), "ok");

        let negotiated = server_task.await.expect("server join");
        assert_eq!(negotiated, Some(NamedGroup::X25519MLKEM768));
    }
}
