use crate::{FetchedImage, Result, Source, SourceError};
use memmap2::MmapOptions;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use thasia_core::models::DiscoveredImage;
use tokio::sync::mpsc;
use walkdir::WalkDir;

const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "avif"];
const MAX_ARCHIVE_IMAGES: usize = 20_000;
const MAX_ARCHIVE_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ARCHIVE_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_ARCHIVE_COMPRESSION_RATIO: u64 = 200;
/// Filesystem writes stop scaling past a few workers (measured on APFS: 4 threads
/// beat 10), and the global rayon pool is left to image processing.
const MAX_EXTRACT_THREADS: usize = 4;
const MMAP_MIN_BYTES: u64 = 1024 * 1024;

/// How many of the archive's images have been extracted so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractProgress {
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Default)]
pub struct LocalSource {
    root: PathBuf,
    _temp_dir_handle: Option<tempfile::TempDir>,
}

impl LocalSource {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            _temp_dir_handle: None,
        }
    }

    /// Use this when source is a ZIP/CBZ that was extracted to a temp dir.
    pub fn from_temp_dir(temp: tempfile::TempDir) -> Self {
        let root = temp.path().to_path_buf();
        Self {
            root,
            _temp_dir_handle: Some(temp),
        }
    }

    /// Extracts a ZIP or CBZ archive to a temp dir and returns a LocalSource over it.
    ///
    /// `on_progress` is called as images are extracted (about once per percent).
    /// Setting `cancel` stops the extraction with [`SourceError::Cancelled`] and
    /// removes the temp dir.
    #[tracing::instrument(skip_all, fields(archive = %path.display()))]
    pub async fn from_archive(
        path: PathBuf,
        cancel: Arc<AtomicBool>,
        on_progress: impl Fn(ExtractProgress) + Send + Sync + 'static,
    ) -> Result<Self> {
        let started = std::time::Instant::now();
        let temp = tempfile::TempDir::new()?;
        let temp_path = temp.path().to_path_buf();

        tokio::task::spawn_blocking(move || {
            let extraction = Extraction::new(&cancel, &on_progress);
            extract_archive_images(&path, &temp_path, &extraction)
        })
        .await??;
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "archive extracted"
        );

        Ok(Self::from_temp_dir(temp))
    }

    /// Returns true if the given path looks like a ZIP or CBZ archive.
    pub fn is_archive(path: &std::path::Path) -> bool {
        matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .as_deref(),
            Some("zip" | "cbz")
        )
    }

    pub fn is_supported_image_path(path: &std::path::Path) -> bool {
        is_supported_image_path(path)
    }
}

impl Source for LocalSource {
    async fn discover(&self) -> Result<mpsc::Receiver<DiscoveredImage>> {
        let (tx, rx) = mpsc::channel(5000);
        let root = self.root.clone();
        let images = tokio::task::spawn_blocking(move || discover_images(&root)).await??;

        tokio::spawn(async move {
            for image in images {
                if tx.send(image).await.is_err() {
                    break;
                }
            }
        });

        Ok(rx)
    }

    async fn fetch(&self, img: &DiscoveredImage) -> Result<FetchedImage> {
        let path = img.absolute_path.clone();
        Ok(tokio::task::spawn_blocking(move || fetch_local_file(&path)).await??)
    }
}

fn discover_images(root: &Path) -> Result<Vec<DiscoveredImage>> {
    let mut entries = WalkDir::new(root)
        .into_iter()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    entries.retain(|entry| entry.file_type().is_file() && is_supported_image_path(entry.path()));
    entries
        .sort_by(|a, b| natord::compare(&a.path().to_string_lossy(), &b.path().to_string_lossy()));

    Ok(entries
        .into_iter()
        .map(|entry| {
            let relative_path = entry
                .path()
                .strip_prefix(root)
                .unwrap_or_else(|_| entry.path())
                .to_string_lossy()
                .into_owned();
            DiscoveredImage {
                absolute_path: entry.into_path(),
                relative_path,
            }
        })
        .collect())
}

fn is_supported_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
}

/// Archive safety limits; tests shrink them instead of writing gigabytes.
#[derive(Clone, Copy)]
struct ArchiveLimits {
    max_images: usize,
    max_entry_bytes: u64,
    max_total_bytes: u64,
    max_compression_ratio: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_images: MAX_ARCHIVE_IMAGES,
            max_entry_bytes: MAX_ARCHIVE_ENTRY_BYTES,
            max_total_bytes: MAX_ARCHIVE_TOTAL_BYTES,
            max_compression_ratio: MAX_ARCHIVE_COMPRESSION_RATIO,
        }
    }
}

impl ArchiveLimits {
    fn validate_entry_size(&self, uncompressed: u64, compressed: u64) -> Result<()> {
        if uncompressed > self.max_entry_bytes {
            return Err(SourceError::archive(format!(
                "Archive entry is too large: {uncompressed} bytes"
            )));
        }
        if compressed > 0 && uncompressed / compressed > self.max_compression_ratio {
            return Err(SourceError::archive(format!(
                "Archive entry compression ratio is suspicious: {uncompressed}:{compressed}"
            )));
        }
        Ok(())
    }
}

fn is_symlink_mode(mode: Option<u32>) -> bool {
    mode.is_some_and(|mode| mode & 0o170000 == 0o120000)
}

/// One validated archive image. The metadata pins what pass 1 validated, so
/// extraction can detect an archive that changed in between.
#[derive(Debug)]
struct ArchiveImage {
    index: usize,
    name: String,
    relative: PathBuf,
    size: u64,
    compressed_size: u64,
    crc32: u32,
}

/// Key under which two entries would land on the same file, including on
/// case-insensitive filesystems.
fn collision_key(relative: &Path) -> String {
    relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Pass 1: validate every entry from central-directory metadata only, returning
/// the images to extract.
fn plan_archive_images<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    limits: &ArchiveLimits,
) -> Result<Vec<ArchiveImage>> {
    let mut images: Vec<ArchiveImage> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total_uncompressed = 0u64;

    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|e| SourceError::archive(format!("Archive read error: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        if is_symlink_mode(entry.unix_mode()) {
            return Err(SourceError::archive(format!(
                "Archive contains a symbolic link: {}",
                entry.name()
            )));
        }
        let Some(relative) = entry.enclosed_name() else {
            return Err(SourceError::archive(format!(
                "Archive contains an unsafe path: {}",
                entry.name()
            )));
        };
        if !is_supported_image_path(&relative) {
            continue;
        }

        limits.validate_entry_size(entry.size(), entry.compressed_size())?;
        total_uncompressed = total_uncompressed.saturating_add(entry.size());
        if total_uncompressed > limits.max_total_bytes {
            return Err(SourceError::archive(format!(
                "Archive is too large after extraction: {total_uncompressed} bytes"
            )));
        }
        if images.len() >= limits.max_images {
            return Err(SourceError::archive(format!(
                "Archive contains too many images: more than {}",
                limits.max_images
            )));
        }
        if !seen.insert(collision_key(&relative)) {
            return Err(SourceError::archive(format!(
                "Archive contains entries that map to the same path: {}",
                entry.name()
            )));
        }

        images.push(ArchiveImage {
            index,
            name: entry.name().to_owned(),
            relative,
            size: entry.size(),
            compressed_size: entry.compressed_size(),
            crc32: entry.crc32(),
        });
    }
    Ok(images)
}

/// Cancellation and progress shared by the extraction workers.
struct Extraction<'a> {
    cancel: &'a AtomicBool,
    on_progress: &'a (dyn Fn(ExtractProgress) + Sync),
    done: AtomicU32,
}

impl<'a> Extraction<'a> {
    fn new(cancel: &'a AtomicBool, on_progress: &'a (dyn Fn(ExtractProgress) + Sync)) -> Self {
        Self {
            cancel,
            on_progress,
            done: AtomicU32::new(0),
        }
    }

    fn check_cancelled(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(SourceError::Cancelled);
        }
        Ok(())
    }

    /// Counts one extracted image out of `total`, reporting about every percent.
    fn entry_done(&self, total: usize) {
        let total = total as u32;
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        if done.is_multiple_of((total / 100).max(1)) || done == total {
            (self.on_progress)(ExtractProgress { done, total });
        }
    }
}

/// Extracts the image entries of `path` below `dest_root`, decompressing in
/// parallel.
fn extract_archive_images(path: &Path, dest_root: &Path, extraction: &Extraction) -> Result<()> {
    extract_archive_images_with_limits(path, dest_root, &ArchiveLimits::default(), extraction)
}

fn extract_archive_images_with_limits(
    path: &Path,
    dest_root: &Path,
    limits: &ArchiveLimits,
    extraction: &Extraction,
) -> Result<()> {
    // Opened once: planning and every worker read this same file, so replacing
    // the path afterwards cannot swap in an unvalidated archive.
    let file = Arc::new(File::open(path)?);
    let images = plan_archive_images(&mut open_archive(&file)?, limits)?;
    extract_planned_images(&file, &images, dest_root, extraction)
}

fn extract_planned_images(
    file: &Arc<File>,
    images: &[ArchiveImage],
    dest_root: &Path,
    extraction: &Extraction,
) -> Result<()> {
    extraction.check_cancelled()?;
    let dirs: HashSet<&Path> = images
        .iter()
        .filter_map(|image| image.relative.parent())
        .collect();
    for dir in dirs {
        std::fs::create_dir_all(dest_root.join(dir))?;
    }

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(MAX_EXTRACT_THREADS)
        .build()
        .map_err(|e| SourceError::archive(format!("Cannot start extraction workers: {e}")))?;
    // Several chunks per worker keep them balanced when entry sizes differ.
    let chunk_len = images.len().div_ceil(MAX_EXTRACT_THREADS * 4).max(1);
    pool.install(|| {
        images
            .par_chunks(chunk_len)
            .try_for_each(|chunk| extract_chunk(file, dest_root, chunk, images.len(), extraction))
    })
}

fn open_archive(file: &Arc<File>) -> Result<zip::ZipArchive<PositionalFile>> {
    Ok(zip::ZipArchive::new(PositionalFile::new(file.clone())?)?)
}

fn extract_chunk(
    file: &Arc<File>,
    dest_root: &Path,
    images: &[ArchiveImage],
    total: usize,
    extraction: &Extraction,
) -> Result<()> {
    let mut archive = open_archive(file)?;
    for image in images {
        extraction.check_cancelled()?;
        let mut entry = archive
            .by_index(image.index)
            .map_err(|e| SourceError::archive(format!("Archive read error: {e}")))?;
        let unchanged = entry.name() == image.name
            && entry.size() == image.size
            && entry.compressed_size() == image.compressed_size
            && entry.crc32() == image.crc32
            && !is_symlink_mode(entry.unix_mode());
        if !unchanged {
            return Err(SourceError::archive(format!(
                "Archive changed during extraction: {}",
                image.name
            )));
        }
        let mut out = File::create(dest_root.join(&image.relative))?;
        copy_bounded(&mut entry, &mut out, image.size)?;
        extraction.entry_done(total);
    }
    Ok(())
}

/// `Read + Seek` over a shared file using positional reads, so workers never
/// share a cursor (a `try_clone`d handle would).
struct PositionalFile {
    file: Arc<File>,
    len: u64,
    pos: u64,
}

impl PositionalFile {
    fn new(file: Arc<File>) -> std::io::Result<Self> {
        let len = file.metadata()?.len();
        Ok(Self { file, len, pos: 0 })
    }
}

impl Read for PositionalFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(&*self.file, buf, self.pos)?;
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(&*self.file, buf, self.pos)?;
        self.pos += read as u64;
        Ok(read)
    }
}

impl Seek for PositionalFile {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let target = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.len.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
        };
        self.pos = target.ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before start of archive",
            )
        })?;
        Ok(self.pos)
    }
}

fn copy_bounded<R: Read, W: Write>(reader: &mut R, writer: &mut W, max_bytes: u64) -> Result<u64> {
    let mut limited = reader.take(max_bytes.saturating_add(1));
    let written = std::io::copy(&mut limited, writer)?;
    if written > max_bytes {
        return Err(SourceError::archive("Archive entry exceeded declared size"));
    }
    Ok(written)
}

fn fetch_local_file(path: &Path) -> std::io::Result<FetchedImage> {
    let mut file = platform::open_file_for_sequential_read(path)?;
    platform::advise_sequential_read(&file);
    let len = file.metadata().map_or(0, |metadata| metadata.len());
    if len >= MMAP_MIN_BYTES {
        match map_file(&file) {
            Ok(map) => return Ok(FetchedImage::Mmap(map)),
            Err(err) => {
                tracing::debug!(
                    "Falling back to buffered read for {}: {err}",
                    path.display()
                );
            }
        }
    }

    read_open_file(&mut file, len).map(FetchedImage::Vec)
}

fn read_open_file(file: &mut File, len: u64) -> std::io::Result<Vec<u8>> {
    let capacity = usize::try_from(len).unwrap_or(0);
    let mut bytes = Vec::with_capacity(capacity);
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn map_file(file: &File) -> std::io::Result<memmap2::Mmap> {
    // SAFETY: The map is read-only and tied to this file's current contents.
    // If the user mutates/truncates source files while conversion is running,
    // the OS may invalidate the mapping; normal conversions treat sources as
    // immutable for the duration of the job.
    unsafe { MmapOptions::new().map(file) }
}

mod platform {
    use std::fs::File;
    use std::path::Path;

    #[cfg(target_os = "windows")]
    pub fn open_file_for_sequential_read(path: &Path) -> std::io::Result<File> {
        use std::os::windows::fs::OpenOptionsExt;

        const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;

        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN)
            .open(path)
    }

    #[cfg(not(target_os = "windows"))]
    pub fn open_file_for_sequential_read(path: &Path) -> std::io::Result<File> {
        File::open(path)
    }

    #[cfg(target_os = "linux")]
    pub fn advise_sequential_read(file: &File) {
        use std::os::fd::AsRawFd;

        // SAFETY: `posix_fadvise` only reads the fd and sets a read-ahead hint;
        // the fd is valid for the lifetime of `file`, and the call cannot touch memory.
        unsafe {
            libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_SEQUENTIAL);
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn advise_sequential_read(_file: &File) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        for (name, data) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    fn extract_quietly(archive: &Path, dest: &Path) -> Result<()> {
        let cancel = AtomicBool::new(false);
        extract_archive_images(archive, dest, &Extraction::new(&cancel, &|_| {}))
    }

    fn extracted(archive_entries: &[(&str, &[u8])]) -> Result<Vec<(String, Vec<u8>)>> {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        write_zip(&archive, archive_entries);
        let dest = work.path().join("out");
        std::fs::create_dir(&dest)?;
        extract_quietly(&archive, &dest)?;
        let mut files: Vec<_> = discover_images(&dest)?
            .into_iter()
            .map(|image| {
                let bytes = std::fs::read(&image.absolute_path).unwrap();
                (image.relative_path.replace('\\', "/"), bytes)
            })
            .collect();
        files.sort();
        Ok(files)
    }

    #[test]
    fn extracts_images_with_paths_and_skips_other_files() {
        let files = extracted(&[
            ("Series/Vol 1/001.jpg", b"one"),
            ("Series/Vol 1/002.PNG", b"two"),
            ("Series/Vol 2/001.webp", b"three"),
            ("Series/notes.txt", b"skip"),
            ("top.avif", b"four"),
        ])
        .unwrap();
        let expected: Vec<(String, Vec<u8>)> = [
            ("Series/Vol 1/001.jpg", "one"),
            ("Series/Vol 1/002.PNG", "two"),
            ("Series/Vol 2/001.webp", "three"),
            ("top.avif", "four"),
        ]
        .into_iter()
        .map(|(name, data)| (name.to_owned(), data.as_bytes().to_vec()))
        .collect();
        assert_eq!(files, expected);
    }

    #[test]
    fn extracts_many_images_across_workers() {
        let names: Vec<String> = (0..200).map(|i| format!("c{}/{i:03}.jpg", i % 7)).collect();
        let payloads: Vec<Vec<u8>> = (0..200u32).map(|i| i.to_le_bytes().repeat(50)).collect();
        let entries: Vec<(&str, &[u8])> = names
            .iter()
            .zip(&payloads)
            .map(|(n, p)| (n.as_str(), p.as_slice()))
            .collect();
        let files = extracted(&entries).unwrap();
        assert_eq!(files.len(), 200);
        for (name, bytes) in &files {
            let i: u32 = name[3..6].parse().unwrap();
            assert_eq!(bytes, &i.to_le_bytes().repeat(50), "{name}");
        }
    }

    #[test]
    fn reports_progress_up_to_the_full_image_count() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        let names: Vec<String> = (0..250).map(|i| format!("ch/{i:03}.png")).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        write_zip(&archive, &entries);
        let dest = work.path().join("out");
        std::fs::create_dir(&dest).unwrap();

        let reports = std::sync::Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let on_progress = |p: ExtractProgress| reports.lock().unwrap().push(p);
        extract_archive_images(&archive, &dest, &Extraction::new(&cancel, &on_progress)).unwrap();

        let reports = reports.into_inner().unwrap();
        assert!(reports.iter().all(|p| p.total == 250));
        assert_eq!(reports.iter().map(|p| p.done).max(), Some(250));
        assert_eq!(reports.len(), 125, "one report every second image");
    }

    #[test]
    fn a_cancelled_extraction_stops_with_cancelled() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        write_zip(&archive, &[("a.png", b"x"), ("b.png", b"y")]);
        let dest = work.path().join("out");
        std::fs::create_dir(&dest).unwrap();

        let cancel = AtomicBool::new(true);
        let err = extract_archive_images(&archive, &dest, &Extraction::new(&cancel, &|_| {}))
            .unwrap_err();

        assert!(matches!(err, SourceError::Cancelled), "{err}");
        assert!(discover_images(&dest).unwrap().is_empty());
    }

    #[test]
    fn rejects_path_traversal_before_extracting_anything() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("evil.cbz");
        write_zip(&archive, &[("ok/001.jpg", b"x"), ("../escape.jpg", b"y")]);
        let dest = work.path().join("out");
        std::fs::create_dir(&dest).unwrap();
        let err = extract_quietly(&archive, &dest).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Archive error: Archive contains an unsafe path: ../escape.jpg"
        );
        assert!(!work.path().join("escape.jpg").exists());
        assert!(!dest.join("ok").exists());
    }

    use zip::CompressionMethod;

    fn plan(entries: &[(&str, &[u8])], limits: &ArchiveLimits) -> Result<Vec<ArchiveImage>> {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        write_zip(&archive, entries);
        let file = Arc::new(File::open(&archive).unwrap());
        plan_archive_images(&mut open_archive(&file).unwrap(), limits)
    }

    fn plan_error(entries: &[(&str, &[u8])], limits: &ArchiveLimits) -> String {
        plan(entries, limits).unwrap_err().to_string()
    }

    fn limits(max_images: usize, max_entry: u64, max_total: u64, max_ratio: u64) -> ArchiveLimits {
        ArchiveLimits {
            max_images,
            max_entry_bytes: max_entry,
            max_total_bytes: max_total,
            max_compression_ratio: max_ratio,
        }
    }

    #[test]
    fn rejects_symlink_entries() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        let mut zip = ZipWriter::new(File::create(&archive).unwrap());
        zip.add_symlink("link.jpg", "/etc/passwd", SimpleFileOptions::default())
            .unwrap();
        zip.finish().unwrap();
        let dest = work.path().join("out");
        std::fs::create_dir(&dest).unwrap();
        let err = extract_quietly(&archive, &dest).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Archive error: Archive contains a symbolic link: link.jpg"
        );
    }

    #[test]
    fn rejects_entry_over_size_cap() {
        assert_eq!(
            plan_error(&[("a.jpg", &[7; 11])], &limits(10, 10, 100, 200)),
            "Archive error: Archive entry is too large: 11 bytes"
        );
    }

    #[test]
    fn rejects_suspicious_compression_ratio() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        let mut zip = ZipWriter::new(File::create(&archive).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("zeros.jpg", options).unwrap();
        zip.write_all(&[0u8; 100_000]).unwrap();
        zip.finish().unwrap();
        let file = Arc::new(File::open(&archive).unwrap());
        let err = plan_archive_images(&mut open_archive(&file).unwrap(), &ArchiveLimits::default())
            .unwrap_err();
        assert!(
            err.to_string().starts_with(
                "Archive error: Archive entry compression ratio is suspicious: 100000:"
            ),
            "{err}"
        );
    }

    #[test]
    fn rejects_total_size_over_cap() {
        assert_eq!(
            plan_error(
                &[("a.jpg", &[1; 6]), ("b.jpg", &[2; 6])],
                &limits(10, 10, 11, 200)
            ),
            "Archive error: Archive is too large after extraction: 12 bytes"
        );
    }

    #[test]
    fn rejects_image_count_over_cap() {
        assert_eq!(
            plan_error(
                &[("a.jpg", b"1"), ("b.jpg", b"2"), ("c.jpg", b"3")],
                &limits(2, 10, 100, 200)
            ),
            "Archive error: Archive contains too many images: more than 2"
        );
    }

    #[test]
    fn rejects_entries_mapping_to_the_same_path() {
        let collisions: [[&str; 2]; 3] = [
            ["a/b.jpg", "a//b.jpg"],
            ["a/b.jpg", "a/./b.jpg"],
            ["Ch/001.JPG", "ch/001.jpg"],
        ];
        for [first, second] in collisions {
            assert_eq!(
                plan_error(&[(first, b"1"), (second, b"2")], &ArchiveLimits::default()),
                format!(
                    "Archive error: Archive contains entries that map to the same path: {second}"
                ),
            );
        }
    }

    #[test]
    fn copy_bounded_rejects_data_beyond_declared_size() {
        let mut sink = Vec::new();
        let err = copy_bounded(&mut &[9u8; 6][..], &mut sink, 5).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Archive error: Archive entry exceeded declared size"
        );
        assert_eq!(
            copy_bounded(&mut &[9u8; 5][..], &mut Vec::new(), 5).unwrap(),
            5
        );
    }

    #[test]
    fn plan_matches_what_extraction_reads() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        let mut zip = ZipWriter::new(File::create(&archive).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("v/1.jpg", options).unwrap();
        zip.write_all(b"hello hello hello").unwrap();
        zip.finish().unwrap();
        let file = Arc::new(File::open(&archive).unwrap());
        let images =
            plan_archive_images(&mut open_archive(&file).unwrap(), &ArchiveLimits::default())
                .unwrap();
        assert_eq!(images.len(), 1);
        let mut zip = open_archive(&file).unwrap();
        let mut entry = zip.by_index(images[0].index).unwrap();
        assert_eq!(entry.name(), images[0].name);
        assert_eq!(entry.size(), images[0].size);
        assert_eq!(entry.compressed_size(), images[0].compressed_size);
        assert_eq!(entry.crc32(), images[0].crc32);
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        assert_eq!(data, b"hello hello hello");
    }

    #[test]
    fn fails_when_archive_changes_after_planning() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("a.cbz");
        write_zip(&archive, &[("a.jpg", b"original")]);
        let file = Arc::new(File::open(&archive).unwrap());
        let images =
            plan_archive_images(&mut open_archive(&file).unwrap(), &ArchiveLimits::default())
                .unwrap();

        // Rewrite the same inode with a different entry at the planned index.
        write_zip(&archive, &[("b.jpg", b"replacement-longer")]);
        let dest = work.path().join("out");
        std::fs::create_dir(&dest).unwrap();
        let err = extract_planned_images(
            &file,
            &images,
            &dest,
            &Extraction::new(&AtomicBool::new(false), &|_| {}),
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Archive error: Archive changed during extraction: a.jpg"
        );
        assert!(!dest.join("a.jpg").exists());
    }
}
