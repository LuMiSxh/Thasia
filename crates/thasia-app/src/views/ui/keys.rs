use crate::theme::{self, ActiveLumi as _};
use gpui_kit::component::h_flex;
use gpui_kit::*;

/// Lumi `<Kbd>`: one bordered mono key box. GPUI Kit's `Kbd` joins the keys of
/// a combo into a single box and uses another font and border colour.
#[derive(IntoElement)]
pub(crate) struct Keycap {
    label: SharedString,
}

impl Keycap {
    pub(crate) fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl RenderOnce for Keycap {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        div()
            .rounded(px(4.))
            .border_1()
            .border_color(lumi.border)
            .bg(lumi.surface)
            .px(px(6.))
            .py(px(2.))
            .font_family(theme::MONO_FAMILY)
            .text_size(px(10.))
            .line_height(px(15.))
            .text_color(lumi.text_muted)
            .child(self.label.to_uppercase())
    }
}

/// Lumi `<KeyComboDisplay>`: a combo such as `⇧→`, `⌘B` or `Ctrl+1` as separate keycaps.
#[derive(IntoElement)]
struct KeyCombo {
    keys: Vec<String>,
}

impl KeyCombo {
    pub(crate) fn new(combo: &str) -> Self {
        Self {
            keys: key_parts(combo),
        }
    }
}

impl RenderOnce for KeyCombo {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        h_flex()
            .items_center()
            .gap_0p5()
            .children(self.keys.into_iter().map(Keycap::new))
    }
}

/// Split a combo into its keys: `+` separates keys, and modifier and arrow
/// glyphs are keys of their own.
fn key_parts(combo: &str) -> Vec<String> {
    const GLYPH_KEYS: &str = "⌘⇧⌥⌃←→↑↓";
    let mut keys = Vec::new();
    for chunk in combo.split('+').filter(|chunk| !chunk.is_empty()) {
        let mut word = String::new();
        for ch in chunk.chars() {
            if GLYPH_KEYS.contains(ch) {
                if !word.is_empty() {
                    keys.push(std::mem::take(&mut word));
                }
                keys.push(ch.to_string());
            } else {
                word.push(ch);
            }
        }
        if !word.is_empty() {
            keys.push(word);
        }
    }
    keys
}

/// Bottom key-hint bar of `(combo, label)` pairs.
#[derive(IntoElement)]
pub(crate) struct KeyHintBar {
    hints: Vec<(String, &'static str)>,
}

impl KeyHintBar {
    pub(crate) fn new(hints: Vec<(String, &'static str)>) -> Self {
        Self { hints }
    }
}

impl RenderOnce for KeyHintBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        h_flex()
            .w_full()
            .h(px(32.))
            .flex_none()
            .items_center()
            .overflow_hidden()
            .px_4()
            .bg(lumi.raised)
            .border_t_1()
            .border_color(lumi.border)
            .children(self.hints.into_iter().map(|(combo, label)| {
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .mr_5()
                    .child(KeyCombo::new(&combo))
                    .child(
                        div()
                            .text_size(px(12.))
                            .whitespace_nowrap()
                            .text_color(lumi.text_muted)
                            .child(label),
                    )
            }))
    }
}
