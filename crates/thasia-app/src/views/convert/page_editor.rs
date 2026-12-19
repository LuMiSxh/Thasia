use crate::app::{AppRoot, PagePreviewState};
use crate::images::CachedImage;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex, v_virtual_list};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;

const MIN_TILE_WIDTH: f32 = 90.0;
const GRID_GAP: f32 = 8.0;
const FILENAME_HEIGHT: f32 = 16.0;

#[derive(Clone)]
struct DraggedPage {
    index: usize,
    label: String,
}

struct DragGhost {
    label: String,
    accent: Hsla,
    bg: Hsla,
    text: Hsla,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px_2p5()
            .py_1()
            .rounded(px(6.))
            .border_1()
            .border_color(self.accent)
            .bg(self.bg)
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.text)
            .child(self.label.clone())
    }
}

impl AppRoot {
    pub(crate) fn render_step_page_editor(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let volumes = &self.wizard.page_edits;
        let active_idx = self.wizard.active_volume_idx;
        let active_vol = volumes.get(active_idx);
        let active_pages = active_vol.map_or(&[][..], |v| v.pages.as_slice());
        let included_count = active_pages.iter().filter(|p| !p.excluded).count();
        let excluded_count = active_pages.len().saturating_sub(included_count);
        let first_non_excluded = active_pages.iter().position(|p| !p.excluded);
        let can_back = self.wizard.can_go_back();

        // Compute responsive column count from window width minus sidebars.
        let win_w = f32::from(window.bounds().size.width);
        let sidebar_w = if self.prefs.sidebar_collapsed {
            48.0
        } else {
            200.0
        };
        let vol_sidebar_w = 176.0;
        let grid_w = (win_w - sidebar_w - vol_sidebar_w - 1.0 - 24.0).max(MIN_TILE_WIDTH);
        let cols = (((grid_w + GRID_GAP) / (MIN_TILE_WIDTH + GRID_GAP)).floor() as usize).max(1);
        let tile_w = ((grid_w - GRID_GAP * (cols.saturating_sub(1) as f32)) / cols as f32)
            .max(MIN_TILE_WIDTH);
        let tile_h = tile_w * 1.5;
        let row_h = tile_h + FILENAME_HEIGHT + GRID_GAP;
        let total_rows = active_pages.len().div_ceil(cols);

        // Volume sidebar
        let vol_sidebar = v_flex()
            .w(px(176.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(palette.border)
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2p5()
                    .border_b_1()
                    .border_color(palette.border)
                    .child(
                        ui::tracked_text("VOLUMES", 12., 0.05)
                            .line_height(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.text_muted),
                    ),
            )
            .child(
                v_flex()
                    .id("page-editor-vol-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .children(volumes.iter().enumerate().map(|(i, ve)| {
                        let is_active = i == active_idx;
                        let count = ve.pages.iter().filter(|p| !p.excluded).count();
                        h_flex()
                            .id(("pe-vol", i))
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .p_2p5()
                            .mb_1()
                            .rounded(px(8.))
                            .border_1()
                            .cursor_pointer()
                            .when(is_active, |s| {
                                s.border_color(palette.accent.opacity(0.4))
                                    .bg(palette.accent.opacity(0.08))
                            })
                            .when(!is_active, |s| {
                                s.border_color(palette.border)
                                    .hover(|h| h.border_color(palette.accent.opacity(0.4)))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.page_editor_select_volume(i, cx);
                            }))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("Vol {}", ve.volume_num)),
                            )
                            .child(ui::Badge::mono(format!("{count}")))
                    })),
            );

        // Toolbar
        let toolbar = h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_3()
            .px_4()
            .py_2p5()
            .border_b_1()
            .border_color(palette.border)
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .child(match active_vol {
                        Some(v) => format!("Volume {}", v.volume_num),
                        None => "Volume —".into(),
                    }),
            )
            .child(ui::Badge::mono(format!("{included_count} included")))
            .when(excluded_count > 0, |row| {
                row.child(
                    ui::Badge::new(format!("{excluded_count} excluded"))
                        .tone(ui::BadgeTone::Warning),
                )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(palette.text_muted)
                    .child("Drag to reorder · click to include or exclude"),
            )
            .child(div().flex_1())
            .child(add_image_button("pe-add-image", cx));

        // Grid area
        let grid_body: AnyElement = if active_pages.is_empty() {
            let empty = ui::EmptyState::new(
                Icon::from(IconName::ImageOff).size(px(24.)),
                "No pages in this volume",
                "Add an image to start building this volume.",
            )
            .actions(add_image_button("pe-empty-add", cx).into_any_element())
            .size_full()
            .into_any_element();
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .px_3()
                .py_3()
                .child(empty)
                .into_any_element()
        } else {
            let row_sizes = Rc::new(vec![size(px(grid_w), px(row_h)); total_rows]);
            let scroll_handle = self.page_grid_scroll.clone();
            let view = cx.entity();

            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .px_3()
                .py_3()
                .on_scroll(cx.listener(|this, _, _, cx| {
                    this.page_editor_note_scroll(cx);
                }))
                .child(
                    v_virtual_list(
                        view,
                        "page-editor-virtual-grid",
                        row_sizes,
                        move |this, range, _window, cx| {
                            let palette = cx.lumi();
                            let pages = this
                                .wizard
                                .page_edits
                                .get(this.wizard.active_volume_idx)
                                .map_or_default(|v| v.pages.clone());

                            // Queue decoding for visible tiles lazily.
                            for row in range.clone() {
                                let start = row * cols;
                                let end = (start + cols).min(pages.len());
                                for edit in &pages[start..end] {
                                    if let Some((path, _)) = this.wizard.resolve_page_meta(edit) {
                                        this.ensure_thumbnail_loaded(path, cx);
                                    }
                                }
                            }

                            range
                                .map(|row| {
                                    let start = row * cols;
                                    let end = (start + cols).min(pages.len());
                                    h_flex()
                                        .w_full()
                                        .gap(px(GRID_GAP))
                                        .pb(px(GRID_GAP))
                                        .children((start..end).map(|idx| {
                                            let edit = &pages[idx];
                                            let meta = this.wizard.resolve_page_meta(edit);
                                            let (path_opt, file_name) = match meta {
                                                Some((p, n)) => (Some(p), n),
                                                None => (None, String::new()),
                                            };
                                            let cached = path_opt
                                                .as_deref()
                                                .and_then(|p| this.thumbnails.get(p))
                                                .cloned();

                                            let is_cover = first_non_excluded == Some(idx);
                                            let is_custom = edit.custom_path.is_some();
                                            let excluded = edit.excluded;
                                            let border_color: Hsla = if is_cover {
                                                palette.accent
                                            } else if excluded {
                                                palette.danger.border
                                            } else if is_custom {
                                                palette.accent_hover
                                            } else {
                                                palette.border
                                            };

                                            let drag_payload = DraggedPage {
                                                index: idx,
                                                label: format!("Page {} · {file_name}", idx + 1),
                                            };
                                            let hover_path = path_opt;
                                            let hover_name = file_name.clone();

                                            v_flex()
                                                .id(("page-tile", idx))
                                                .group("page-tile")
                                                .w(px(tile_w))
                                                .flex_none()
                                                .when(excluded, |s| s.opacity(0.4))
                                                .on_drag(drag_payload, move |drag, _, _, cx| {
                                                    let label = drag.label.clone();
                                                    cx.new(|_| DragGhost {
                                                        label,
                                                        accent: palette.accent,
                                                        bg: palette.raised,
                                                        text: palette.text,
                                                    })
                                                })
                                                .on_drop(cx.listener(
                                                    move |this, dragged: &DraggedPage, _, cx| {
                                                        this.wizard
                                                            .reorder_page(dragged.index, idx);
                                                        this.page_editor_hide_preview(cx);
                                                        cx.notify();
                                                    },
                                                ))
                                                .on_hover(cx.listener(
                                                    move |this, hovered, _, cx| {
                                                        if *hovered {
                                                            if let Some(path) = hover_path.clone() {
                                                                this.page_editor_schedule_preview(
                                                                    path,
                                                                    hover_name.clone(),
                                                                    idx + 1,
                                                                    excluded,
                                                                    is_custom,
                                                                    cx,
                                                                );
                                                            }
                                                        } else {
                                                            this.page_editor_hide_preview(cx);
                                                        }
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .id(("page-tile-btn", idx))
                                                        .relative()
                                                        .w(px(tile_w))
                                                        .h(px(tile_h))
                                                        .rounded(px(6.))
                                                        .border_2()
                                                        .border_color(border_color)
                                                        .when(excluded, |s| s.border_dashed())
                                                        .when(!is_cover, |s| {
                                                            s.group_drag_over::<DraggedPage>(
                                                                "page-tile",
                                                                move |style| {
                                                                    style.border_color(
                                                                        palette.accent.opacity(0.5),
                                                                    )
                                                                },
                                                            )
                                                        })
                                                        .bg(palette.surface)
                                                        .overflow_hidden()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.wizard
                                                                    .toggle_page_excluded(idx);
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(match cached {
                                                            Some(CachedImage::Ready(image)) => {
                                                                img(ImageSource::Render(image))
                                                                    .size_full()
                                                                    .object_fit(ObjectFit::Cover)
                                                                    .into_any_element()
                                                            }
                                                            Some(CachedImage::Failed) => div()
                                                                .size_full()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .child(
                                                                    Icon::from(IconName::RefreshCw)
                                                                        .size(px(16.))
                                                                        .text_color(
                                                                            palette.text_muted,
                                                                        ),
                                                                )
                                                                .into_any_element(),
                                                            _ => div()
                                                                .size_full()
                                                                .bg(palette.bg)
                                                                .into_any_element(),
                                                        })
                                                        .when(is_cover, |tile| {
                                                            tile.child(tile_badge(
                                                                px(4.),
                                                                ui::Badge::accent("Cover")
                                                                    .text_size(px(8.)),
                                                            ))
                                                        })
                                                        .when(is_custom, |tile| {
                                                            tile.child(tile_badge(
                                                                if is_cover {
                                                                    px(28.)
                                                                } else {
                                                                    px(4.)
                                                                },
                                                                ui::Badge::new("Added")
                                                                    .text_size(px(8.)),
                                                            ))
                                                        })
                                                        .when(excluded, |tile| {
                                                            tile.child(
                                                                div()
                                                                    .absolute()
                                                                    .inset_0()
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .child(
                                                                        Icon::from(
                                                                            IconName::EyeOff,
                                                                        )
                                                                        .size(px(18.))
                                                                        .text_color(
                                                                            palette.text_muted,
                                                                        ),
                                                                    ),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .mt_1()
                                                        .h(px(12.))
                                                        .w_full()
                                                        .truncate()
                                                        .text_center()
                                                        .text_size(px(8.))
                                                        .line_height(px(12.))
                                                        .text_color(palette.text_muted)
                                                        .child(file_name),
                                                )
                                        }))
                                })
                                .collect()
                        },
                    )
                    .track_scroll(&scroll_handle)
                    .size_full(),
                )
                .into_any_element()
        };

        let preview_overlay = self
            .page_preview
            .as_ref()
            .map(|p| render_hover_preview(p, window, cx));

        let footer = h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_2()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(palette.border)
            .child(
                ui::Button::secondary("pe-back", "Back")
                    .icon(IconName::ArrowLeft)
                    .disabled(!can_back)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.wizard_go_back(window, cx);
                    })),
            )
            .child(div().flex_1())
            .child(
                ui::Button::secondary("pe-next", "Next")
                    .trailing_icon(IconName::ArrowRight)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.wizard_try_next(window, cx);
                    })),
            );

        h_flex()
            .size_full()
            .overflow_hidden()
            .child(vol_sidebar)
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(toolbar)
                    .child(grid_body)
                    .when_some(preview_overlay, |this, overlay| this.child(overlay))
                    .child(footer),
            )
            .into_any_element()
    }
}

/// A `Cover` or `Added` badge centred `top` px below the tile's top edge.
fn tile_badge(top: Pixels, badge: ui::Badge) -> Div {
    div()
        .absolute()
        .top(top)
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(badge)
}

fn add_image_button(id: &'static str, cx: &mut Context<AppRoot>) -> ui::Button {
    ui::Button::secondary(id, "Add image")
        .sm()
        .icon(IconName::Plus)
        .icon_size(px(13.))
        .on_click(cx.listener(|this, _, window, cx| {
            this.page_editor_add_images(window, cx);
        }))
}

/// The hover preview card, centred in `inset-x-48 top-16 bottom-16` of the grid column.
fn render_hover_preview(preview: &PagePreviewState, window: &Window, cx: &App) -> AnyElement {
    let palette = cx.lumi();
    let viewport = window.viewport_size();
    let max_card_width = px(672.).min(viewport.width * 0.7);
    div()
        .absolute()
        .left(px(192.))
        .right(px(192.))
        .top(px(64.))
        .bottom(px(64.))
        .flex()
        .items_center()
        .justify_center()
        .child(
            v_flex()
                .max_w(max_card_width)
                .max_h_full()
                .rounded(px(8.))
                .border_1()
                .border_color(palette.border)
                .bg(palette.bg.opacity(0.95))
                .shadow_2xl()
                .overflow_hidden()
                .child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .bg(palette.raised)
                        .border_b_1()
                        .border_color(palette.border)
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .font_weight(FontWeight::BOLD)
                                .child(format!("Page {}", preview.page_number)),
                        )
                        .when(preview.excluded, |row| {
                            row.child(ui::Badge::new("Excluded").tone(ui::BadgeTone::Danger))
                        })
                        .when(preview.custom, |row| row.child(ui::Badge::accent("Added")))
                        .child(div().flex_1())
                        .child(
                            div()
                                .truncate()
                                .text_size(px(10.))
                                .line_height(px(15.))
                                .text_color(palette.text_muted)
                                .child(preview.file_name.clone()),
                        ),
                )
                .child(
                    div()
                        .min_h_0()
                        .p_3()
                        .bg(palette.scrim.opacity(0.2))
                        .flex()
                        .justify_center()
                        .child(
                            img(ImageSource::Render(preview.image.clone()))
                                .max_h(viewport.height * 0.7)
                                .max_w_full()
                                .object_fit(ObjectFit::Contain)
                                .rounded(px(4.)),
                        ),
                ),
        )
        .into_any_element()
}
