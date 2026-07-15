//! Raw directory generator — dumps processed images to a flat directory.

use crate::{Generator, PackagerError, Result, transaction};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use thasia_core::{models::ProcessedImage, sanitize_filename_component};

pub struct RawGenerator {
    output_path: PathBuf,
    staging_dir: Option<tempfile::TempDir>,
}

impl RawGenerator {
    pub fn new() -> Self {
        Self {
            output_path: PathBuf::new(),
            staging_dir: None,
        }
    }
}

impl Default for RawGenerator {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Generator for RawGenerator {
    async fn init(&mut self, output_dir: &Path, volume_name: &str) -> Result<()> {
        let safe_volume_name = sanitize_filename_component(volume_name)?;
        tokio::fs::create_dir_all(output_dir).await?;
        self.output_path = output_dir.join(safe_volume_name);
        self.staging_dir = Some(transaction::staging_dir(output_dir).await?);
        Ok(())
    }

    async fn add_page(&mut self, img: ProcessedImage) -> Result<()> {
        let filename = format!(
            "page_{:04}.{}",
            (img.parsed_data.page_number as u32) + 1,
            img.ext
        );
        let staging_dir = self
            .staging_dir
            .as_ref()
            .ok_or(PackagerError::NotInitialized("raw staging directory"))?;
        let dest = staging_dir.path().join(filename);
        tokio::fs::write(dest, &img.image_data).await?;
        Ok(())
    }

    fn output_path(&self) -> Option<PathBuf> {
        if self.output_path.as_os_str().is_empty() {
            None
        } else {
            Some(self.output_path.clone())
        }
    }

    async fn finalize(mut self: Box<Self>) -> Result<()> {
        let staging_dir = self
            .staging_dir
            .take()
            .ok_or(PackagerError::NotInitialized("raw staging directory"))?;
        transaction::commit(staging_dir.path(), &self.output_path).await
    }
}
