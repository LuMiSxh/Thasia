//! Raw directory generator — dumps processed images to a flat directory.

use crate::{PackagerError, Result, transaction};
use std::path::{Path, PathBuf};
use thasia_core::{models::ProcessedImage, sanitize_filename_component};

#[derive(Default)]
pub struct RawGenerator {
    output_path: PathBuf,
    staging_dir: Option<tempfile::TempDir>,
}

impl RawGenerator {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn init(&mut self, output_dir: &Path, volume_name: &str) -> Result<()> {
        let safe_volume_name = sanitize_filename_component(volume_name)?;
        tokio::fs::create_dir_all(output_dir).await?;
        self.output_path = output_dir.join(safe_volume_name);
        self.staging_dir = Some(transaction::staging_dir(output_dir).await?);
        Ok(())
    }

    pub async fn add_page(&mut self, img: ProcessedImage) -> Result<()> {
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

    pub fn output_path(&self) -> Option<PathBuf> {
        (!self.output_path.as_os_str().is_empty()).then(|| self.output_path.clone())
    }

    pub async fn finalize(mut self) -> Result<()> {
        let staging_dir = self
            .staging_dir
            .take()
            .ok_or(PackagerError::NotInitialized("raw staging directory"))?;
        transaction::commit(staging_dir.path(), &self.output_path).await
    }
}
