mod cbz;
mod epub;
mod error;
mod raw;
mod transaction;

pub use cbz::CbzGenerator;
pub use epub::EpubGenerator;
pub use error::{PackagerError, Result};
pub use raw::RawGenerator;

use async_trait::async_trait;
use std::path::{Path, PathBuf};
use thasia_core::models::ProcessedImage;

#[cfg(test)]
mod tests;

#[async_trait]
pub trait Generator: Send {
    async fn init(&mut self, output_dir: &Path, volume_name: &str) -> Result<()>;
    async fn add_page(&mut self, image: ProcessedImage) -> Result<()>;
    fn output_path(&self) -> Option<PathBuf>;
    async fn finalize(self: Box<Self>) -> Result<()>;
}
