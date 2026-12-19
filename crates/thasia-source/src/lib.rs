pub mod error;
pub mod local;
pub mod prelude;
pub mod suwayomi;
mod transaction;

pub use error::{Result, SourceError};
pub use local::{ExtractProgress, LocalSource};

use memmap2::Mmap;
use std::future::Future;
use thasia_core::models::DiscoveredImage;
use tokio::sync::mpsc;

pub enum FetchedImage {
    Vec(Vec<u8>),
    Mmap(Mmap),
}

impl FetchedImage {
    pub fn byte_len(&self) -> usize {
        self.as_ref().len()
    }

    pub fn into_vec(self) -> Vec<u8> {
        match self {
            Self::Vec(bytes) => bytes,
            Self::Mmap(map) => map[..].to_vec(),
        }
    }
}

impl AsRef<[u8]> for FetchedImage {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::Vec(bytes) => bytes,
            Self::Mmap(map) => map,
        }
    }
}

pub trait Source: Send + Sync {
    /// Recursively discovers image files and streams them into an async channel.
    fn discover(&self) -> impl Future<Output = Result<mpsc::Receiver<DiscoveredImage>>> + Send;

    /// Reads the raw bytes of a discovered image.
    fn fetch(&self, img: &DiscoveredImage) -> impl Future<Output = Result<FetchedImage>> + Send;

    /// Suggested maximum in-flight `fetch` calls. Local FS reads don't benefit
    /// from more than ~4-8 concurrency; network/archive sources may want more.
    /// Override per impl; default tuned for local disks.
    fn fetch_concurrency_hint(&self) -> usize {
        8
    }
}
