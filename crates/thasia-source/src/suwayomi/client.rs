use crate::suwayomi::types::{
    ChapterMeta, ExtensionInfo, MangaDetail, SearchPage, SearchResult, SourceInfo,
};
use crate::transaction;
use crate::{Result, SourceError};
use futures_util::StreamExt;
use regex::Regex;
use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tracing::warn;

const MAX_CHAPTER_PAGES: usize = 20_000;
const MAX_PAGE_BYTES: usize = 128 * 1024 * 1024;
const NO_PAGES: &str = "This chapter has no pages. It may be hosted on an external site.";

#[derive(Clone)]
pub struct SuwayomiClient {
    base_url: String,
    graphql_url: String,
    http: reqwest::Client,
}

impl SuwayomiClient {
    /// Connects to the local Suwayomi-Server instance over plain HTTP on `127.0.0.1`
    /// (loopback-only; TLS / post-quantum key exchange is out of scope here).
    pub fn new(port: u16) -> Self {
        Self {
            base_url: format!("http://127.0.0.1:{port}/api/v1"),
            graphql_url: format!("http://127.0.0.1:{port}/api/graphql"),
            http: reqwest::Client::new(),
        }
    }

    pub async fn list_extensions(&self) -> Result<Vec<ExtensionInfo>> {
        let mutation = r#"
            mutation FetchExtensions {
                fetchExtensions(input: {}) {
                    extensions {
                        pkgName
                        name
                        lang
                        versionName
                        isInstalled
                    }
                }
            }
        "#;
        let resp: FetchExtensionsResponse = self.query(mutation, None).await?;
        Ok(resp
            .fetch_extensions
            .extensions
            .into_iter()
            .map(|e| ExtensionInfo {
                pkg_name: e.pkg_name,
                name: e.name,
                lang: Some(e.lang),
                version_name: Some(e.version_name),
                installed: e.is_installed,
            })
            .collect())
    }

    pub async fn install_extension(&self, pkg: &str) -> Result<()> {
        self.update_extension(pkg, "install").await
    }

    pub async fn uninstall_extension(&self, pkg: &str) -> Result<()> {
        self.update_extension(pkg, "uninstall").await
    }

    async fn update_extension(&self, pkg: &str, action: &str) -> Result<()> {
        let mutation = r#"
            mutation UpdateExtension($id: String!, $patch: UpdateExtensionPatchInput!) {
                updateExtension(input: { id: $id, patch: $patch }) {
                    extension {
                        pkgName
                    }
                }
            }
        "#;
        let vars = serde_json::json!({ "id": pkg, "patch": { action: true } });
        let resp: UpdateExtensionResponse = self.query(mutation, Some(vars)).await?;
        resp.update_extension
            .extension
            .map(|_| ())
            .ok_or_else(|| SourceError::suwayomi(format!("Unknown extension: {pkg}")))
    }

    pub async fn list_sources(&self) -> Result<Vec<SourceInfo>> {
        let query = r#"
            query GetSources {
                sources {
                    nodes {
                        id
                        name
                        lang
                    }
                }
            }
        "#;
        let resp: SourcesResponse = self.query(query, None).await?;
        Ok(resp
            .sources
            .nodes
            .into_iter()
            .map(|s| SourceInfo {
                id: s.id,
                name: s.name,
                lang: s.lang,
            })
            .collect())
    }

    pub async fn search(&self, source_id: &str, q: &str, page: u32) -> Result<SearchPage> {
        // Suwayomi v2.x exposes source catalog search as a mutation, not a nested
        // query field. `type: SEARCH` fetches results matching the given query;
        // `POPULAR` / `LATEST` are the other variants for browse pages.
        let mutation = r#"
            mutation FetchSourceManga($source: LongString!, $query: String, $page: Int!) {
                fetchSourceManga(input: {
                    source: $source
                    query: $query
                    page: $page
                    type: SEARCH
                }) {
                    hasNextPage
                    mangas {
                        id
                        title
                        thumbnailUrl
                    }
                }
            }
        "#;
        let vars = serde_json::json!({
            "source": source_id,
            "query": q,
            "page": page
        });
        let resp: SearchResponse = self.query(mutation, Some(vars)).await?;
        let payload = resp.fetch_source_manga;
        Ok(SearchPage {
            results: payload
                .mangas
                .into_iter()
                .map(|item| SearchResult {
                    id: item.id,
                    title: item.title,
                    thumbnail_url: self.absolute_url(item.thumbnail_url),
                })
                .collect(),
            has_next_page: payload.has_next_page,
        })
    }

    pub async fn manga(&self, manga_id: i64) -> Result<MangaDetail> {
        let query = r#"
            query GetManga($id: Int!) {
                manga(id: $id) {
                    id
                    title
                    author
                    artist
                    description
                    thumbnailUrl
                }
            }
        "#;
        let vars = serde_json::json!({ "id": manga_id });
        let resp: MangaResponse = self.query(query, Some(vars)).await?;
        let m = resp.manga;
        Ok(MangaDetail {
            id: m.id,
            title: m.title,
            author: m.author,
            artist: m.artist,
            description: m.description,
            thumbnail_url: self.absolute_url(m.thumbnail_url),
        })
    }

    pub async fn chapters(&self, manga_id: i64) -> Result<Vec<ChapterMeta>> {
        let mutation = r#"
            mutation FetchChapters($id: Int!) {
                fetchChapters(input: { mangaId: $id }) {
                    chapters {
                        id
                        name
                        chapterNumber
                        scanlator
                        isDownloaded
                    }
                }
            }
        "#;
        let vars = serde_json::json!({ "id": manga_id });
        // fetchChapters refreshes the chapter list from the remote source and
        // returns the fetched rows on current Suwayomi versions. Failure is
        // non-fatal: we fall back to whatever Suwayomi has cached.
        match self
            .query::<FetchChaptersResponse>(mutation, Some(vars.clone()))
            .await
        {
            Ok(resp) => {
                return Ok(resp
                    .fetch_chapters
                    .chapters
                    .into_iter()
                    .map(chapter_meta)
                    .collect());
            }
            Err(error) => {
                warn!(%error, manga_id, "fetchChapters mutation failed; using the cached list")
            }
        }

        let query = r#"
            query GetChapters($id: Int!) {
                manga(id: $id) {
                    chapters {
                        nodes {
                            id
                            name
                            chapterNumber
                            scanlator
                            isDownloaded
                        }
                    }
                }
            }
        "#;
        let resp: ChaptersResponse = self.query(query, Some(vars)).await?;
        Ok(resp
            .manga
            .chapters
            .nodes
            .into_iter()
            .map(chapter_meta)
            .collect())
    }

    #[tracing::instrument(level = "debug", skip(self, destination))]
    pub async fn download_chapter_pages(&self, chapter_id: i64, destination: &Path) -> Result<()> {
        let mutation = r#"
            mutation FetchChapterPages($id: Int!) {
                fetchChapterPages(input: { chapterId: $id }) {
                    pages
                }
            }
        "#;
        let vars = serde_json::json!({ "id": chapter_id });
        let resp: FetchChapterPagesResponse = self.query(mutation, Some(vars)).await?;
        let pages = resp.fetch_chapter_pages.pages;
        if pages.is_empty() {
            return Err(SourceError::suwayomi(NO_PAGES));
        }
        if pages.len() > MAX_CHAPTER_PAGES {
            return Err(SourceError::suwayomi(format!(
                "Chapter {chapter_id} returned too many pages ({})",
                pages.len()
            )));
        }

        tracing::debug!(pages = pages.len(), "chapter pages listed");
        let parent = destination.parent().ok_or_else(|| {
            SourceError::suwayomi("Chapter download destination has no parent directory")
        })?;
        tokio::fs::create_dir_all(parent).await?;
        let staging = transaction::staging_dir(parent, ".chapter-download-").await?;

        let semaphore = Arc::new(Semaphore::new(8));
        let mut tasks = JoinSet::new();

        for (index, page_url) in pages.into_iter().enumerate() {
            let client = self.clone();
            let semaphore = semaphore.clone();
            let destination = staging.path().to_path_buf();
            tasks.spawn(async move {
                let _permit = semaphore.acquire_owned().await.map_err(|e| {
                    SourceError::suwayomi(format!("Page download worker failed: {e}"))
                })?;
                client
                    .download_page_image(index, &page_url, &destination)
                    .await
            });
        }

        while let Some(result) = tasks.join_next().await {
            result??;
        }

        transaction::replace_directory(
            staging.path(),
            destination,
            ".chapter-backup-",
            "chapter download",
        )
        .await
    }

    async fn download_page_image(
        &self,
        index: usize,
        page_url: &str,
        destination: &Path,
    ) -> Result<()> {
        let url = self
            .absolute_url(Some(page_url.to_string()))
            .unwrap_or_else(|| page_url.to_string());
        let response = self.http.get(url).send().await.map_err(request_error)?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let final_url = response.url().to_string();
        if response
            .content_length()
            .is_some_and(|length| length > MAX_PAGE_BYTES as u64)
        {
            return Err(SourceError::suwayomi(format!(
                "Page {} is larger than the {} MiB limit",
                index + 1,
                MAX_PAGE_BYTES / 1024 / 1024
            )));
        }
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            tracing::debug!(%status, body = body.trim(), "page request failed");
            return Err(status_failure(status, &body));
        }
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(request_error)?;
            if bytes.len().saturating_add(chunk.len()) > MAX_PAGE_BYTES {
                return Err(SourceError::suwayomi(format!(
                    "Page {} exceeded the {} MiB limit",
                    index + 1,
                    MAX_PAGE_BYTES / 1024 / 1024
                )));
            }
            bytes.extend_from_slice(&chunk);
        }
        let extension = image_extension(content_type.as_deref(), &final_url).ok_or_else(|| {
            SourceError::suwayomi(format!("Page {} is not a supported image", index + 1))
        })?;
        if !matches_image_signature(&bytes, extension) {
            return Err(SourceError::suwayomi(format!(
                "Page {} did not contain valid {extension} image data",
                index + 1
            )));
        }
        let path = destination.join(format!("{:03}.{extension}", index + 1));
        tracing::trace!(
            page = index + 1,
            bytes = bytes.len(),
            extension,
            "page downloaded"
        );
        tokio::fs::write(path, bytes).await?;
        Ok(())
    }

    async fn query<T: DeserializeOwned>(
        &self,
        query: &str,
        variables: Option<serde_json::Value>,
    ) -> Result<T> {
        let body = serde_json::json!({
            "query": query,
            "variables": variables.unwrap_or(serde_json::json!({}))
        });

        let response = self
            .http
            .post(&self.graphql_url)
            .json(&body)
            .send()
            .await
            .map_err(request_error)?;

        let status = response.status();
        let text = response.text().await.map_err(request_error)?;

        if !status.is_success() {
            tracing::debug!(%status, body = text.trim(), "GraphQL request failed");
            return Err(status_failure(status, &text));
        }

        parse_graphql(&text)
    }

    fn absolute_url(&self, url: Option<String>) -> Option<String> {
        let url = url?;
        if url.starts_with("http://") || url.starts_with("https://") {
            return Some(url);
        }
        if url.starts_with('/') {
            let origin = self.base_url.trim_end_matches("/api/v1");
            return Some(format!("{origin}{url}"));
        }
        Some(url)
    }
}

#[derive(Deserialize)]
struct GqlResponse {
    data: Option<serde_json::Value>,
    errors: Option<Vec<GqlError>>,
}

#[derive(Deserialize)]
struct GqlError {
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchExtensionsResponse {
    fetch_extensions: ExtensionListGql,
}

#[derive(Deserialize)]
struct ExtensionListGql {
    extensions: Vec<ExtensionGql>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExtensionGql {
    pkg_name: String,
    name: String,
    lang: String,
    version_name: String,
    is_installed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateExtensionResponse {
    update_extension: UpdateExtensionPayload,
}

#[derive(Deserialize)]
struct UpdateExtensionPayload {
    extension: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct SourcesResponse {
    sources: SourceNodeListGql,
}

#[derive(Deserialize)]
struct SourceNodeListGql {
    nodes: Vec<SourceGql>,
}

#[derive(Deserialize)]
struct SourceGql {
    id: String,
    name: String,
    lang: Option<String>,
}

// `fetchSourceManga` mutation payload — top-level key in the GraphQL `data` object.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchResponse {
    fetch_source_manga: FetchSourceMangaPayload,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchSourceMangaPayload {
    has_next_page: bool,
    mangas: Vec<MangaResultGql>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MangaResultGql {
    id: i64,
    title: String,
    thumbnail_url: Option<String>,
}

#[derive(Deserialize)]
struct MangaResponse {
    manga: MangaGql,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MangaGql {
    id: i64,
    title: String,
    author: Option<String>,
    artist: Option<String>,
    description: Option<String>,
    thumbnail_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchChaptersResponse {
    fetch_chapters: FetchChaptersPayload,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchChaptersPayload {
    chapters: Vec<ChapterGql>,
}

#[derive(Deserialize)]
struct ChaptersResponse {
    manga: MangaChaptersGql,
}

#[derive(Deserialize)]
struct MangaChaptersGql {
    chapters: ChapterNodesGql,
}

#[derive(Deserialize)]
struct ChapterNodesGql {
    nodes: Vec<ChapterGql>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterGql {
    id: i64,
    name: String,
    chapter_number: f32,
    scanlator: Option<String>,
    is_downloaded: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchChapterPagesResponse {
    fetch_chapter_pages: FetchChapterPagesPayload,
}

#[derive(Deserialize)]
struct FetchChapterPagesPayload {
    pages: Vec<String>,
}

fn chapter_meta(chapter: ChapterGql) -> ChapterMeta {
    let volume_number = parse_volume_from_name(&chapter.name);
    ChapterMeta {
        id: chapter.id,
        name: chapter.name,
        chapter_number: chapter.chapter_number,
        volume_number,
        scanlator: chapter.scanlator,
        downloaded: chapter.is_downloaded,
    }
}

// The pattern is a constant literal, so compilation cannot fail at runtime.
static VOLUME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bvol(?:ume)?\.?\s*(\d+)\b").expect("volume regex is a valid literal")
});

fn parse_volume_from_name(name: &str) -> Option<u32> {
    let captures = VOLUME_RE.captures(name)?;
    captures.get(1)?.as_str().parse().ok()
}

fn image_extension(content_type: Option<&str>, url: &str) -> Option<&'static str> {
    if let Some(content_type) = content_type {
        let mime = content_type
            .split_once(';')
            .map_or(content_type, |(mime, _)| mime);
        return match mime.trim().to_ascii_lowercase().as_str() {
            "image/jpeg" | "image/jpg" => Some("jpg"),
            "image/png" => Some("png"),
            "image/webp" => Some("webp"),
            "image/avif" => Some("avif"),
            _ => None,
        };
    }

    let path = url.split_once('?').map_or(url, |(path, _)| path);
    match Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => Some("jpg"),
        Some("png") => Some("png"),
        Some("webp") => Some("webp"),
        Some("avif") => Some("avif"),
        _ => None,
    }
}

fn matches_image_signature(bytes: &[u8], extension: &str) -> bool {
    match extension {
        "jpg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12).is_some_and(|tag| tag == b"WEBP"),
        "avif" => {
            bytes.get(4..8).is_some_and(|tag| tag == b"ftyp")
                && bytes.get(8..32.min(bytes.len())).is_some_and(|brands| {
                    brands
                        .windows(4)
                        .any(|brand| brand == b"avif" || brand == b"avis")
                })
        }
        _ => false,
    }
}

/// A failed field is reported as `null` data next to `errors`, so the errors are
/// read before `data` is given its type.
fn parse_graphql<T: DeserializeOwned>(text: &str) -> Result<T> {
    let response: GqlResponse = serde_json::from_str(text)?;
    if let Some(error) = response.errors.iter().flatten().next() {
        tracing::debug!(message = %error.message, "GraphQL error");
        return Err(graphql_failure(&error.message));
    }
    let data = response
        .data
        .ok_or_else(|| SourceError::suwayomi("GraphQL response contained no data and no errors"))?;
    Ok(serde_json::from_value(data)?)
}

/// Classifies a GraphQL error message, whose first line says what happened and
/// whose remaining lines are a Java stack trace.
fn graphql_failure(message: &str) -> SourceError {
    let line = message.lines().next().unwrap_or_default().trim();
    let line = line
        .strip_prefix("Exception while fetching data (")
        .and_then(|rest| rest.split_once(") : "))
        .map_or(line, |(_, reason)| reason);
    if let Some(status) = upstream_status(line) {
        return status_failure(status, "");
    }
    let lower = line.to_ascii_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") {
        SourceError::Unavailable("The source took too long to respond.".into())
    } else if lower.starts_with("collection is empty") {
        SourceError::suwayomi(NO_PAGES)
    } else if line.is_empty() {
        SourceError::suwayomi("The source reported an unknown error.")
    } else {
        SourceError::suwayomi(line)
    }
}

/// The status in Suwayomi's `HTTP error <code>` report of a source request.
fn upstream_status(text: &str) -> Option<StatusCode> {
    let (_, rest) = text.split_once("HTTP error ")?;
    StatusCode::from_bytes(rest.get(..3)?.as_bytes()).ok()
}

fn status_failure(status: StatusCode, body: &str) -> SourceError {
    let status = upstream_status(body).unwrap_or(status);
    let code = status.as_u16();
    match status {
        StatusCode::TOO_MANY_REQUESTS => SourceError::RateLimited,
        StatusCode::FORBIDDEN => {
            SourceError::suwayomi("The source blocked the request (HTTP 403).")
        }
        status if status.is_server_error() => SourceError::Unavailable(format!(
            "The source is having trouble (HTTP {code}). Try again later."
        )),
        _ => SourceError::suwayomi(format!("The source answered with HTTP {code}.")),
    }
}

fn request_error(error: reqwest::Error) -> SourceError {
    tracing::debug!(?error, "request failed");
    if error.is_connect() {
        SourceError::ServerUnreachable
    } else if error.is_timeout() {
        SourceError::Unavailable("The request timed out.".into())
    } else {
        SourceError::Unavailable("The connection was interrupted.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FetchChapterPagesResponse, image_extension, matches_image_signature, parse_graphql,
        parse_volume_from_name, status_failure,
    };
    use crate::SourceError;
    use reqwest::StatusCode;

    fn page_list_error(message: &str) -> SourceError {
        let payload = serde_json::json!({
            "data": { "fetchChapterPages": null },
            "errors": [{ "message": message }],
        });
        parse_graphql::<FetchChapterPagesResponse>(&payload.to_string())
            .err()
            .expect("payload carries an error")
    }

    #[test]
    fn a_rate_limited_page_list_is_its_own_error() {
        let error = page_list_error(
            "Exception while fetching data (/fetchChapterPages) : HTTP error 429\r\n\r\neu.kanade.tachiyomi.network.HttpException: HTTP error 429\n\tat keiyoushi.b.v.a(...)",
        );
        assert!(matches!(error, SourceError::RateLimited), "{error:?}");
        assert_eq!(
            error.to_string(),
            "The source is limiting requests. Wait a few minutes and try again."
        );
    }

    #[test]
    fn graphql_errors_are_one_line_without_prefix_or_stack_trace() {
        let error = page_list_error(
            "Exception while fetching data (/fetchChapterPages) : Manga not found\r\n\r\njava.lang.Exception\n\tat a.b(...)",
        );
        assert_eq!(error.to_string(), "Manga not found");
        let empty = page_list_error(
            "Exception while fetching data (/fetchChapterPages) : Collection is empty.\r\n\r\njava.util.NoSuchElementException",
        );
        assert_eq!(
            empty.to_string(),
            "This chapter has no pages. It may be hosted on an external site."
        );
    }

    #[test]
    fn page_request_statuses_are_classified() {
        let limited = status_failure(StatusCode::TOO_MANY_REQUESTS, "");
        assert!(matches!(limited, SourceError::RateLimited));
        let wrapped = status_failure(StatusCode::INTERNAL_SERVER_ERROR, "HTTP error 429");
        assert!(matches!(wrapped, SourceError::RateLimited));
        let down = status_failure(StatusCode::BAD_GATEWAY, "");
        assert!(matches!(down, SourceError::Unavailable(_)));
        assert_eq!(
            status_failure(StatusCode::FORBIDDEN, "").to_string(),
            "The source blocked the request (HTTP 403)."
        );
    }

    #[test]
    fn parse_volume_from_name_cases() {
        let cases = [
            ("Vol.1 Ch.1 - Raphtalia and Boss", Some(1)),
            (
                "Vol.2 Ch.11 - The Hero's Slave is an Angel of Liberty",
                Some(2),
            ),
            ("Volume 3 Chapter 5", Some(3)),
            ("Vol. 4", Some(4)),
            ("vol3", Some(3)),
            ("Chapter 5", None),
            ("Oneshot", None),
        ];

        for (name, expected) in cases {
            assert_eq!(parse_volume_from_name(name), expected, "{name}");
        }
    }

    #[test]
    fn page_extension_rejects_unsupported_content() {
        assert_eq!(image_extension(Some("image/png"), "page"), Some("png"));
        assert_eq!(image_extension(Some("image/gif"), "page.gif"), None);
        assert_eq!(image_extension(Some("text/html"), "page"), None);
        assert_eq!(
            image_extension(None, "https://example.test/page.webp?token=x"),
            Some("webp")
        );
    }

    #[test]
    fn image_signatures_reject_html_with_an_image_extension() {
        assert!(matches_image_signature(b"\xff\xd8\xffpayload", "jpg"));
        assert!(matches_image_signature(b"\x89PNG\r\n\x1a\npayload", "png"));
        assert!(!matches_image_signature(
            b"<html>not an image</html>",
            "jpg"
        ));
    }
}
