use super::{ConvertError, ConvertResult};
use crate::state::{PageEditSource, VolumeEdit};
use std::collections::BTreeMap;
use std::path::Path;
use thasia_core::prelude::{ChapterIdentifier, DiscoveredImage, ParsedImage};
use thasia_source::LocalSource;

const MAX_CUSTOM_IMAGE_BYTES: u64 = 512 * 1024 * 1024;

/// Materialize the final ordered page list for one VolumeEdit by looking each
/// PageEditEntry up in the scan map or constructing a custom-path entry.
pub(crate) async fn resolve_edit_pages(
    edit: &VolumeEdit,
    scan_map: &BTreeMap<u32, Vec<ParsedImage>>,
) -> ConvertResult<Vec<ParsedImage>> {
    let mut final_pages = Vec::new();

    for entry in &edit.pages {
        if entry.excluded {
            continue;
        }

        match &entry.source {
            PageEditSource::Original {
                page_index,
                source_volume_num,
            } => {
                let src_vol = source_volume_num.unwrap_or(edit.volume_num);
                let page = scan_map
                    .get(&src_vol)
                    .and_then(|v| v.get(*page_index as usize))
                    .ok_or(ConvertError::MissingOriginalPage {
                        volume_num: src_vol,
                        page_index: *page_index,
                    })?;
                final_pages.push(page.clone());
            }
            PageEditSource::Custom { path } => {
                final_pages.push(custom_page(edit.volume_num, final_pages.len(), path).await?);
            }
        }
    }

    if final_pages.is_empty() {
        return Err(ConvertError::EmptyVolume {
            volume_num: edit.volume_num,
        });
    }

    for (i, page) in final_pages.iter_mut().enumerate() {
        page.page_number = i as f32;
    }
    Ok(final_pages)
}

async fn custom_page(
    volume_num: u32,
    page_index: usize,
    path: &Path,
) -> ConvertResult<ParsedImage> {
    let path = path.to_path_buf();
    validate_custom_image_path(&path).await?;
    let relative_path = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();

    Ok(ParsedImage {
        source: DiscoveredImage {
            absolute_path: path,
            relative_path,
        },
        identifier: ChapterIdentifier {
            volume: Some(volume_num),
            chapter: None,
        },
        page_number: page_index as f32,
        is_cover: page_index == 0,
    })
}

async fn validate_custom_image_path(path: &Path) -> ConvertResult<()> {
    if !LocalSource::is_supported_image_path(path) {
        return Err(ConvertError::UnsupportedCustomImage {
            path: path.to_path_buf(),
        });
    }
    let metadata =
        tokio::fs::metadata(path)
            .await
            .map_err(|source| ConvertError::CustomImageMetadata {
                path: path.to_path_buf(),
                source,
            })?;
    if !metadata.is_file() {
        return Err(ConvertError::CustomImageNotFile {
            path: path.to_path_buf(),
        });
    }
    if metadata.len() > MAX_CUSTOM_IMAGE_BYTES {
        return Err(ConvertError::CustomImageTooLarge {
            path: path.to_path_buf(),
            bytes: metadata.len(),
        });
    }
    Ok(())
}
