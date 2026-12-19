use crate::{PackagerError, Result, transaction};
use async_zip::{
    Compression, ZipEntryBuilder, base::write::ZipFileWriter as BaseZipFileWriter,
    tokio::write::ZipFileWriter,
};
use std::path::{Path, PathBuf};
use thasia_core::{
    escape_xml_text,
    models::{Direction, OutputFormat, ProcessedImage},
    sanitize_filename_component,
};
use tokio::fs::File;

const COMIC_INFO: &str = include_str!("../templates/comic_info.xml");

/// What `ComicInfo.xml` says about the volume beyond its title and page count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComicMetadata {
    /// Series name, written as `<Series>`.
    pub series: Option<String>,
    /// Volume number, written as `<Number>` and `<Volume>` when known.
    pub volume: Option<u32>,
    /// Reading direction, written into `<Manga>`.
    pub direction: Direction,
}

impl ComicMetadata {
    fn series_lines(&self) -> String {
        let mut lines = String::new();
        if let Some(series) = &self.series {
            lines.push_str(&format!(
                "    <Series>{}</Series>\n",
                escape_xml_text(series)
            ));
        }
        if let Some(volume) = self.volume {
            lines.push_str(&format!("    <Number>{volume}</Number>\n"));
            lines.push_str(&format!("    <Volume>{volume}</Volume>\n"));
        }
        lines
    }

    fn manga(&self) -> &'static str {
        match self.direction {
            Direction::Rtl => "YesAndRightToLeft",
            Direction::Ltr => "Yes",
        }
    }
}

/// Render `ComicInfo.xml` for a volume.
pub(crate) fn comic_info_xml(title: &str, page_count: u32, metadata: &ComicMetadata) -> String {
    COMIC_INFO
        .replace("%title%", &escape_xml_text(title))
        .replace("%series%", &metadata.series_lines())
        .replace("%pagecount%", &page_count.to_string())
        .replace("%manga%", metadata.manga())
}

#[derive(Default)]
pub struct CbzGenerator {
    writer: Option<ZipFileWriter<File>>,
    output_path: Option<PathBuf>,
    staging_path: Option<tempfile::TempPath>,
    volume_name: String,
    page_count: u32,
    metadata: ComicMetadata,
}

impl CbzGenerator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_metadata(mut self, metadata: ComicMetadata) -> Self {
        self.metadata = metadata;
        self
    }

    pub async fn init(&mut self, output_dir: &Path, volume_name: &str) -> Result<()> {
        tokio::fs::create_dir_all(output_dir).await?;
        let path = crate::output_path(OutputFormat::Cbz, output_dir, volume_name)?;
        let staging_path = transaction::staging_file(output_dir).await?;
        let file = File::create(&staging_path).await?;
        self.writer = Some(BaseZipFileWriter::with_tokio(file));
        self.output_path = Some(path);
        self.staging_path = Some(staging_path);
        self.volume_name = sanitize_filename_component(volume_name)?;
        Ok(())
    }

    pub async fn add_page(&mut self, img: ProcessedImage) -> Result<()> {
        let writer = self
            .writer
            .as_mut()
            .ok_or(PackagerError::NotInitialized("CBZ writer"))?;

        // page_number is f32 (parser/sort key) but the caller reassigns it to
        // sequential integers before this point, so cast back for filename formatting.
        let filename = format!(
            "page_{:04}.{}",
            (img.parsed_data.page_number as u32) + 1,
            img.ext
        );
        // AVIF and WebP are already compressed — use Stored to avoid double compression.
        let compression = match img.ext.as_str() {
            "avif" | "webp" => Compression::Stored,
            _ => Compression::Deflate,
        };

        let builder = ZipEntryBuilder::new(filename.into(), compression);
        writer.write_entry_whole(builder, &img.image_data).await?;

        self.page_count += 1;
        Ok(())
    }

    pub fn output_path(&self) -> Option<PathBuf> {
        self.output_path.clone()
    }

    pub async fn finalize(mut self) -> Result<()> {
        let mut writer = self
            .writer
            .take()
            .ok_or(PackagerError::NotInitialized("CBZ writer"))?;

        let xml = comic_info_xml(&self.volume_name, self.page_count, &self.metadata);

        let builder = ZipEntryBuilder::new("ComicInfo.xml".into(), Compression::Deflate);
        writer.write_entry_whole(builder, xml.as_bytes()).await?;

        writer.close().await?;
        let staging_path = self
            .staging_path
            .take()
            .ok_or(PackagerError::NotInitialized("CBZ staging path"))?;
        let output_path = self
            .output_path
            .as_deref()
            .ok_or(PackagerError::NotInitialized("CBZ output path"))?;
        transaction::commit(&staging_path, output_path).await
    }
}
