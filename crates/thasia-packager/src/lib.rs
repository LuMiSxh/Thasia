mod cbz;
mod epub;
mod error;
mod raw;
mod transaction;

pub use cbz::{CbzGenerator, ComicMetadata};
pub use epub::EpubGenerator;
pub use error::{PackagerError, Result};
pub use raw::RawGenerator;

use std::path::{Path, PathBuf};
use thasia_core::{
    models::{OutputFormat, ProcessedImage},
    sanitize_filename_component,
};

/// Where a volume called `volume_name` is written inside `output_dir`.
pub fn output_path(format: OutputFormat, output_dir: &Path, volume_name: &str) -> Result<PathBuf> {
    let name = sanitize_filename_component(volume_name)?;
    Ok(match format {
        OutputFormat::Cbz => output_dir.join(format!("{name}.cbz")),
        OutputFormat::Epub => output_dir.join(format!("{name}.epub")),
        OutputFormat::Raw => output_dir.join(name),
    })
}

#[cfg(test)]
mod tests;

/// The container writers, dispatched statically.
pub enum Generator {
    Cbz(CbzGenerator),
    Epub(EpubGenerator),
    Raw(RawGenerator),
}

impl Generator {
    pub async fn init(&mut self, output_dir: &Path, volume_name: &str) -> Result<()> {
        match self {
            Self::Cbz(g) => g.init(output_dir, volume_name).await,
            Self::Epub(g) => g.init(output_dir, volume_name).await,
            Self::Raw(g) => g.init(output_dir, volume_name).await,
        }?;
        tracing::debug!(output = ?self.output_path(), "package opened");
        Ok(())
    }

    pub async fn add_page(&mut self, image: ProcessedImage) -> Result<()> {
        match self {
            Self::Cbz(g) => g.add_page(image).await,
            Self::Epub(g) => g.add_page(image).await,
            Self::Raw(g) => g.add_page(image).await,
        }
    }

    pub fn output_path(&self) -> Option<PathBuf> {
        match self {
            Self::Cbz(g) => g.output_path(),
            Self::Epub(g) => g.output_path(),
            Self::Raw(g) => g.output_path(),
        }
    }

    pub async fn finalize(self) -> Result<()> {
        let output = self.output_path();
        match self {
            Self::Cbz(g) => g.finalize().await,
            Self::Epub(g) => g.finalize().await,
            Self::Raw(g) => g.finalize().await,
        }?;
        tracing::debug!(?output, "package finalized");
        Ok(())
    }
}
