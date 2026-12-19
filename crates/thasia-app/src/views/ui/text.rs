use gpui_kit::component::h_flex;
use gpui_kit::*;

/// Text with CSS-style `letter-spacing` (GPUI has none): each glyph gets a
/// trailing gap of `tracking_em` of the font size. Single-glyph boxes measure
/// about 0.4px wider than the glyph advance, which `BOX_PADDING` takes back.
pub(crate) fn tracked_text(text: &str, size: f32, tracking_em: f32) -> Div {
    const BOX_PADDING: f32 = 0.4;
    let tracking = px(size * tracking_em - BOX_PADDING);
    h_flex()
        .text_size(px(size))
        .children(text.chars().map(|ch| {
            if ch == ' ' {
                div().w(px(size * 0.3) + tracking)
            } else {
                div().mr(tracking).child(ch.to_string())
            }
        }))
}

pub(crate) fn format_duration(seconds: Option<f64>) -> String {
    let Some(secs) = seconds else {
        return "—".into();
    };
    if !secs.is_finite() {
        return "—".into();
    }
    let clamped = secs.max(0.0);
    if clamped < 60.0 {
        return format!("{clamped:.0}s");
    }
    let minutes = (clamped / 60.0).floor() as u64;
    let rest = (clamped % 60.0).round() as u64;
    format!("{minutes}m {rest:02}s")
}

pub(crate) fn format_rate(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "—".into();
    }
    if value >= 10.0 {
        format!("{value:.1} pages/s")
    } else {
        format!("{value:.2} pages/s")
    }
}
