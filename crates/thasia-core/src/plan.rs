//! Shared conversion-plan types and helpers used by the Tauri backend.

use crate::models::ParsedImage;

/// How chapters/scan-volumes are grouped into output volumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(
    feature = "tauri",
    derive(serde::Serialize, serde::Deserialize, specta::Type)
)]
#[cfg_attr(feature = "tauri", serde(rename_all = "snake_case"))]
pub enum BundleMode {
    /// Group pages by detected volume number.
    #[default]
    Auto,
    /// Merge everything into a single output volume.
    Flatten,
}

/// Options that drive how output volume filenames are constructed.
#[derive(Debug, Clone)]
pub struct VolumeNaming<'a> {
    pub name: &'a str,
    pub separator: &'a str,
    pub hide_single_volume: bool,
}

/// One output volume: identifier, final filename, and the pages it contains.
#[derive(Debug)]
pub struct VolumePlan {
    pub volume_num: u32,
    pub display_name: String,
    pub pages: Vec<ParsedImage>,
}

/// Construct the user-facing filename for an output volume.
pub fn build_volume_name(naming: &VolumeNaming, vol_num: u32, total_volumes: usize) -> String {
    if total_volumes <= 1 && naming.hide_single_volume {
        naming.name.to_string()
    } else {
        format!("{}{}{}", naming.name, naming.separator, vol_num)
    }
}

/// Wrap each (volume_num, pages) group with its display name.
pub fn apply_naming(
    groups: Vec<(u32, Vec<ParsedImage>)>,
    naming: &VolumeNaming,
) -> Vec<VolumePlan> {
    let total = groups.len();
    groups
        .into_iter()
        .map(|(vol_num, pages)| VolumePlan {
            volume_num: vol_num,
            display_name: build_volume_name(naming, vol_num, total),
            pages,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_volume_name_hides_when_single_and_flag_set() {
        let n = VolumeNaming {
            name: "Manga",
            separator: " - ",
            hide_single_volume: true,
        };
        assert_eq!(build_volume_name(&n, 1, 1), "Manga");
    }

    #[test]
    fn build_volume_name_shows_number_for_multi() {
        let n = VolumeNaming {
            name: "Manga",
            separator: " - ",
            hide_single_volume: true,
        };
        assert_eq!(build_volume_name(&n, 3, 5), "Manga - 3");
    }

    #[test]
    fn build_volume_name_shows_number_when_flag_unset() {
        let n = VolumeNaming {
            name: "Manga",
            separator: " - ",
            hide_single_volume: false,
        };
        assert_eq!(build_volume_name(&n, 1, 1), "Manga - 1");
    }
}
