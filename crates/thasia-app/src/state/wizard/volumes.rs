use super::*;

impl WizardState {
    /// Start editing the size of output volume `idx`; returns its current size.
    pub(crate) fn begin_volume_edit(&mut self, idx: usize) -> Option<usize> {
        let original = *self.volume_sizes.get(idx)?;
        self.editing_volume = Some(EditingVolume { idx, original });
        Some(original)
    }

    /// Apply the text typed into the volume-size field; text that is not a
    /// number counts as 0, which the volume blocker reports.
    pub(crate) fn apply_volume_edit_text(&mut self, text: &str) {
        if let Some(editing) = self.editing_volume
            && let Some(slot) = self.volume_sizes.get_mut(editing.idx)
        {
            *slot = text.trim().parse().unwrap_or(0);
        }
    }

    pub(crate) fn finish_volume_edit(&mut self) {
        self.editing_volume = None;
    }

    pub(crate) fn cancel_volume_edit(&mut self) -> bool {
        let Some(editing) = self.editing_volume.take() else {
            return false;
        };
        if let Some(slot) = self.volume_sizes.get_mut(editing.idx) {
            *slot = editing.original;
        }
        true
    }

    pub(crate) fn apply_source_path(&mut self, path: String) {
        self.scan_error = None;
        self.scan_warnings.clear();
        self.completed_steps.clear();
        let inferred = infer_output_name(&path);
        self.source_path = path;
        self.scan_result = None;
        self.page_edits.clear();
        self.volume_sizes.clear();
        if (!self.output_name_pinned || self.output_name.trim().is_empty()) && !inferred.is_empty()
        {
            self.output_name = inferred;
            self.output_name_pinned = false;
        }
    }

    /// Set a name the user typed or a caller supplied; later source picks keep it.
    pub(crate) fn set_output_name(&mut self, name: String) {
        self.output_name = name;
        self.output_name_pinned = true;
    }

    pub(crate) fn set_scan_result(&mut self, volumes: Vec<VolumeMeta>) {
        self.page_edits = volumes
            .iter()
            .map(|vol| WizardVolumeEdit {
                volume_num: vol.volume_num,
                pages: (0..vol.pages.len())
                    .map(|i| WizardPageEdit {
                        original_page_index: Some(i as u32),
                        source_volume_num: Some(vol.volume_num),
                        custom_path: None,
                        excluded: false,
                    })
                    .collect(),
            })
            .collect();
        self.scan_result = Some(volumes);
        self.volume_sizes = self.initial_volume_sizes();
        self.active_volume_idx = 0;
    }

    pub(crate) fn select_image_format(&mut self, format: ImageFormat) {
        self.image_format = format;
        if format == ImageFormat::Original {
            self.max_width = None;
            self.force_reencode = false;
            self.clean_tones = false;
            self.color_enhance = ColorEnhanceMode::Off;
            self.sharpen = SharpenMode::Off;
            self.auto_crop = false;
            self.crop_padding = 0;
            self.moire_reduction = false;
            self.eink_dither = false;
            self.split_double_page = false;
            self.advanced_open = false;
        }
    }

    pub(crate) fn reconcile_bundling(&mut self) {
        if self.bundle == BundleMode::Flatten && self.page_edits.len() > 1 {
            let first_num = self.page_edits.first().map_or(1, |v| v.volume_num);
            let pages = self.page_edits.drain(..).flat_map(|v| v.pages).collect();
            self.page_edits = vec![WizardVolumeEdit {
                volume_num: first_num,
                pages,
            }];
            self.active_volume_idx = 0;
        } else if self.bundle == BundleMode::Auto
            && let Some(scans) = &self.scan_result
            && self.page_edits.len() == 1
            && scans.len() > 1
        {
            self.page_edits = scans
                .iter()
                .map(|vol| WizardVolumeEdit {
                    volume_num: vol.volume_num,
                    pages: (0..vol.pages.len())
                        .map(|i| WizardPageEdit {
                            original_page_index: Some(i as u32),
                            source_volume_num: Some(vol.volume_num),
                            custom_path: None,
                            excluded: false,
                        })
                        .collect(),
                })
                .collect();
            self.volume_sizes = self.initial_volume_sizes();
        }
    }

    pub(crate) fn volume_unit(&self) -> &'static str {
        if self.scan_result.as_ref().is_some_and(|s| s.len() > 1) {
            "chapter"
        } else {
            "page"
        }
    }

    pub(crate) fn volume_total(&self) -> usize {
        let Some(scans) = &self.scan_result else {
            return 0;
        };
        if scans.len() > 1 {
            scans.len()
        } else {
            scans.first().map_or(0, |s| s.pages.len())
        }
    }

    pub(crate) fn initial_volume_sizes(&self) -> Vec<usize> {
        let Some(scans) = &self.scan_result else {
            return Vec::new();
        };
        if scans.is_empty() {
            return Vec::new();
        }
        if scans.len() == 1 {
            let count = self
                .page_edits
                .first()
                .map_or_else(|| scans[0].pages.len(), |v| v.pages.len());
            return vec![count];
        }
        let mut groups = Vec::new();
        let mut last_vol: Option<u32> = None;
        let mut count = 0usize;
        for scan in scans {
            if last_vol != Some(scan.source_volume_num) {
                if count > 0 {
                    groups.push(count);
                }
                last_vol = Some(scan.source_volume_num);
                count = 1;
            } else {
                count += 1;
            }
        }
        if count > 0 {
            groups.push(count);
        }
        groups
    }

    pub(super) fn volume_assignment_blocker(&self) -> Option<Blocker> {
        let total = self.volume_total();
        let unit = self.volume_unit();
        let used: usize = self.volume_sizes.iter().sum();
        let message = if self.volume_sizes.is_empty() {
            "Add at least one output volume.".to_string()
        } else if used < total {
            let rem = total - used;
            format!(
                "Assign the remaining {rem} {unit}{} to a volume.",
                if rem == 1 { "" } else { "s" }
            )
        } else if used > total {
            let over = used - total;
            format!(
                "Reduce the volume sizes — {over} {unit}{} over the total.",
                if over == 1 { "" } else { "s" }
            )
        } else if self.volume_sizes.contains(&0) {
            "Each volume must contain at least one item.".to_string()
        } else {
            return None;
        };
        Some(Blocker::new(BlockedField::Volumes, message))
    }

    pub(crate) fn commit_volume_assignment(&mut self) {
        let Some(scans) = &self.scan_result else {
            return;
        };
        let new_edits = if scans.len() > 1 {
            let mut offset = 0usize;
            self.volume_sizes
                .iter()
                .enumerate()
                .map(|(out_idx, &count)| {
                    let end = (offset + count).min(scans.len());
                    let slice = &scans[offset..end];
                    offset = end;
                    let pages = slice
                        .iter()
                        .flat_map(|sv| {
                            (0..sv.pages.len()).map(move |pi| WizardPageEdit {
                                original_page_index: Some(pi as u32),
                                source_volume_num: Some(sv.volume_num),
                                custom_path: None,
                                excluded: false,
                            })
                        })
                        .collect();
                    WizardVolumeEdit {
                        volume_num: (out_idx + 1) as u32,
                        pages,
                    }
                })
                .collect()
        } else {
            let src_vol_num = scans.first().map_or(1, |s| s.volume_num);
            let mut offset = 0usize;
            self.volume_sizes
                .iter()
                .enumerate()
                .map(|(out_idx, &count)| {
                    let start = offset;
                    offset += count;
                    let pages = (0..count)
                        .map(|pi| WizardPageEdit {
                            original_page_index: Some((start + pi) as u32),
                            source_volume_num: Some(src_vol_num),
                            custom_path: None,
                            excluded: false,
                        })
                        .collect();
                    WizardVolumeEdit {
                        volume_num: (out_idx + 1) as u32,
                        pages,
                    }
                })
                .collect()
        };
        self.page_edits = new_edits;
        self.active_volume_idx = 0;
    }

    pub(super) fn review_blocker(&self) -> Option<Blocker> {
        let message = if self.page_edits.is_empty() {
            "There are no volumes to convert.".to_string()
        } else {
            let empty = self
                .page_edits
                .iter()
                .find(|vol| vol.pages.iter().all(|p| p.excluded))?;
            format!("Volume {} has no included pages.", empty.volume_num)
        };
        Some(Blocker::new(BlockedField::Review, message))
    }

    pub(crate) fn toggle_page_excluded(&mut self, page_idx: usize) {
        if let Some(vol) = self.page_edits.get_mut(self.active_volume_idx)
            && let Some(page) = vol.pages.get_mut(page_idx)
        {
            page.excluded.toggle();
        }
    }

    pub(crate) fn reorder_page(&mut self, from_idx: usize, to_idx: usize) {
        if from_idx == to_idx {
            return;
        }
        if let Some(vol) = self.page_edits.get_mut(self.active_volume_idx)
            && from_idx < vol.pages.len()
            && to_idx < vol.pages.len()
        {
            let moved = vol.pages.remove(from_idx);
            vol.pages.insert(to_idx, moved);
        }
    }

    pub(crate) fn add_custom_pages(&mut self, paths: Vec<PathBuf>) {
        if let Some(vol) = self.page_edits.get_mut(self.active_volume_idx) {
            for path in paths.into_iter().rev() {
                vol.pages.insert(
                    0,
                    WizardPageEdit {
                        original_page_index: None,
                        source_volume_num: None,
                        custom_path: Some(path),
                        excluded: false,
                    },
                );
            }
        }
    }

    pub(crate) fn resolve_page_meta(&self, edit: &WizardPageEdit) -> Option<(PathBuf, String)> {
        if let Some(path) = &edit.custom_path {
            let name = path
                .file_name()
                .map_or_else(|| "custom".into(), |n| n.to_string_lossy().into_owned());
            return Some((path.clone(), name));
        }
        let page_idx = edit.original_page_index? as usize;
        let vol_num = edit.source_volume_num.or_else(|| {
            self.page_edits
                .get(self.active_volume_idx)
                .map(|v| v.volume_num)
        })?;
        let scan_vol = self
            .scan_result
            .as_ref()?
            .iter()
            .find(|v| v.volume_num == vol_num)?;
        let page = scan_vol.pages.get(page_idx)?;
        Some((page.path.clone(), page.file_name.clone()))
    }
}
