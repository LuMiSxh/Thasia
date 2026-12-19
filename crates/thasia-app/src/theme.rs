//! Lumi design tokens, derived from the app avatar (espresso, umber, copper,
//! amber-gold, peach, rose-taupe), and their mapping onto GPUI Kit theme tokens.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, Rgba, px, rgb};

/// Foreground, fill and outline of a status tone (success, warning, danger, info).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tone {
    pub fg: Hsla,
    pub bg: Hsla,
    pub border: Hsla,
}

fn tone(fg: u32, bg: u32, border: u32) -> Tone {
    Tone {
        fg: rgb(fg).into(),
        bg: rgb(bg).into(),
        border: rgb(border).into(),
    }
}

/// Lumi colours for one appearance mode. Every colour is opaque unless noted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lumi {
    /// Window background.
    pub bg: Hsla,
    /// Panels, sidebar, cards and badges.
    pub surface: Hsla,
    /// Elements lifted above a surface: selected segment, hovered row, dialog.
    pub raised: Hsla,
    /// Translucent hairline for dividers and card edges (decorative).
    pub border: Hsla,
    /// Edge of an interactive control (input, toggle, segmented control, step
    /// circle); at least 3:1 against `bg`, `surface` and `raised`.
    pub border_strong: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    /// Accent for text, icons, outlines and the focus ring; at least 4.5:1 on `bg`.
    pub accent: Hsla,
    /// Hover variant of `accent` for outlines.
    pub accent_hover: Hsla,
    /// Solid accent fill (toggle track, completed step, progress, selection).
    pub accent_fill: Hsla,
    /// Text and icons on `accent_fill` and on the primary gradient.
    pub on_accent: Hsla,
    /// Start and end of the primary-action gradient (135deg).
    pub accent_gradient: [Hsla; 2],
    pub success: Tone,
    pub warning: Tone,
    pub danger: Tone,
    pub info: Tone,
    /// Base of every dimming layer over content or images; apply an opacity.
    pub scrim: Hsla,
    /// Text on a `scrim` layer.
    pub on_scrim: Hsla,
    /// Modal backdrop: `scrim` at the opacity that suits the theme.
    pub overlay: Hsla,
    /// Knob of an unchecked toggle; drawn with a `border_strong` edge.
    pub toggle_thumb: Hsla,
    pub volume_slots: [Hsla; 5],
}

/// The active palette is a GPUI global so components read it at render time
/// instead of taking it as an argument. [`apply`] replaces it on a theme switch.
impl Global for Lumi {}

/// `cx.lumi()` on any context that derefs to [`App`].
pub(crate) trait ActiveLumi {
    fn lumi(&self) -> Lumi;
}

impl ActiveLumi for App {
    fn lumi(&self) -> Lumi {
        *self.global::<Lumi>()
    }
}

fn lumi(dark: bool) -> Lumi {
    let color = |hex: u32| Hsla::from(rgb(hex));
    if dark {
        Lumi {
            bg: color(0x120e0d),
            surface: color(0x191513),
            raised: color(0x251f1c),
            border: color(0xd9cdc6).opacity(0.10),
            border_strong: color(0x7a6e6a),
            text: color(0xf1ece9),
            text_muted: color(0xb8aca8),
            accent: color(0xd7a864),
            accent_hover: color(0xe6c082),
            accent_fill: color(0xd7a864),
            on_accent: color(0x21120a),
            accent_gradient: [color(0xe8c284), color(0xbe814f)],
            success: tone(0xbbd6a9, 0x1f291a, 0x577749),
            warning: tone(0xe7ca86, 0x302414, 0x836739),
            danger: tone(0xe5aaa2, 0x351916, 0x83453e),
            info: tone(0xceb6b1, 0x281e1c, 0x665651),
            scrim: color(0x0c0605),
            on_scrim: color(0xfff4ea),
            overlay: color(0x0c0605).opacity(0.5),
            toggle_thumb: color(0xb8aca8),
            volume_slots: [
                color(0xd7a864),
                color(0x98bb88),
                color(0x89a7c0),
                color(0xb294bf),
                color(0xd28d94),
            ],
        }
    } else {
        Lumi {
            bg: color(0xf0ece8),
            surface: color(0xf8f6f3),
            raised: color(0xfefdfc),
            border: color(0x48382e).opacity(0.14),
            border_strong: color(0x837872),
            text: color(0x231b18),
            text_muted: color(0x5d514e),
            accent: color(0x8e5230),
            accent_hover: color(0x704124),
            accent_fill: color(0xdfae65),
            on_accent: color(0x2a1508),
            accent_gradient: [color(0xe5b973), color(0xcb9053)],
            success: tone(0x486837, 0xeff4e9, 0xb8cea7),
            warning: tone(0x77562a, 0xf9f1df, 0xdec284),
            danger: tone(0x944035, 0xf8eae7, 0xd6aaa3),
            info: tone(0x654c47, 0xf1e9e6, 0xcebbb5),
            scrim: color(0x1d120e),
            on_scrim: color(0xfff4ea),
            overlay: color(0x1d120e).opacity(0.28),
            toggle_thumb: color(0xfefdfc),
            volume_slots: [
                color(0xa36838),
                color(0x5b864a),
                color(0x4d729a),
                color(0x845d9a),
                color(0xaf5566),
            ],
        }
    }
}

/// The accent fill as 8-bit channels, for the hero halo baked into the avatar.
pub(crate) fn halo_rgb(dark: bool) -> [u8; 3] {
    let Rgba { r, g, b, .. } = lumi(dark).accent_fill.into();
    [r, g, b].map(|channel| (channel * 255.0).round() as u8)
}

/// Anasthasia applies `font-anasthasia-mono` to badges, key caps and code; all
/// other text falls through to the platform UI font.
pub(crate) const MONO_FAMILY: &str = "JetBrains Mono";

/// Register the bundled JetBrains Mono faces (medium and bold, the weights the
/// UI renders).
pub(crate) fn load_fonts(cx: &mut App) {
    let faces: [&'static [u8]; 2] = [
        include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
    ];
    if let Err(error) = cx
        .text_system()
        .add_fonts(faces.into_iter().map(std::borrow::Cow::Borrowed).collect())
    {
        tracing::warn!(%error, "could not register bundled fonts");
    }
}

/// Switch GPUI Kit between its light and dark registry themes, publish the
/// matching [`Lumi`] global, then overlay the palette on every semantic token
/// the app draws with. Callers re-render their views afterwards.
pub(crate) fn apply(cx: &mut App, dark: bool) {
    let palette = lumi(dark);
    cx.set_global(palette);
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    Theme::update(cx, |theme| {
        theme.font_family = ".SystemUIFont".into();
        theme.mono_font_family = MONO_FAMILY.into();
        // Root derives the rem size from this; 16 makes spacing utilities match Tailwind.
        theme.font_size = px(16.);
        theme.mono_font_size = px(12.5);
        theme.radius = px(8.);
        theme.radius_lg = px(12.);

        let colors = &mut theme.colors;
        colors.background = palette.bg;
        colors.foreground = palette.text;
        colors.border = palette.border;
        colors.input = palette.border_strong;
        colors.ring = palette.accent;
        colors.muted = palette.surface;
        colors.muted_foreground = palette.text_muted;
        colors.accent = palette.surface;
        colors.accent_foreground = palette.text;
        colors.primary = palette.accent_fill;
        colors.primary_hover = palette.accent_fill.opacity(0.9);
        colors.primary_active = palette.accent_fill.opacity(0.9);
        colors.primary_foreground = palette.on_accent;
        colors.secondary = palette.surface;
        colors.secondary_hover = palette.raised;
        colors.secondary_active = palette.raised;
        colors.secondary_foreground = palette.text;
        colors.popover = palette.surface;
        colors.popover_foreground = palette.text;
        colors.sidebar = palette.surface;
        colors.sidebar_foreground = palette.text;
        colors.sidebar_border = palette.border;
        colors.sidebar_accent = palette.raised;
        colors.sidebar_accent_foreground = palette.accent;
        colors.sidebar_primary = palette.accent_fill;
        colors.sidebar_primary_foreground = palette.on_accent;
        colors.title_bar = palette.surface;
        colors.title_bar_border = palette.border;
        colors.selection = palette.accent_fill.opacity(0.28);
        colors.list = palette.raised;
        colors.list_hover = palette.accent_fill.opacity(0.12);
        colors.list_active = palette.accent_fill.opacity(0.20);
        colors.list_active_border = palette.accent;
        colors.switch = palette.bg;
        colors.switch_thumb = palette.toggle_thumb;
        colors.drag_border = palette.accent;
        colors.drop_target = palette.accent_fill.opacity(0.18);
        colors.progress_bar = palette.accent_fill;
        colors.overlay = palette.overlay;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(channel: f32) -> f32 {
        if channel <= 0.03928 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(color: Hsla) -> f32 {
        let Rgba { r, g, b, .. } = color.into();
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    /// WCAG 2.x contrast ratio of two opaque colours.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    const TEXT: f32 = 4.5;
    const COMPONENT: f32 = 3.0;

    #[test]
    fn text_pairs_reach_aa_in_both_themes() {
        for dark in [true, false] {
            let l = lumi(dark);
            let mut pairs = vec![
                ("text/bg", l.text, l.bg),
                ("text/surface", l.text, l.surface),
                ("text/raised", l.text, l.raised),
                ("text_muted/bg", l.text_muted, l.bg),
                ("text_muted/surface", l.text_muted, l.surface),
                ("text_muted/raised", l.text_muted, l.raised),
                ("accent/bg", l.accent, l.bg),
                ("accent/surface", l.accent, l.surface),
                ("accent/raised", l.accent, l.raised),
                ("on_accent/accent_fill", l.on_accent, l.accent_fill),
                (
                    "on_accent/gradient start",
                    l.on_accent,
                    l.accent_gradient[0],
                ),
                ("on_accent/gradient end", l.on_accent, l.accent_gradient[1]),
                ("danger/bg", l.danger.fg, l.bg),
            ];
            for (name, tone) in [
                ("success", l.success),
                ("warning", l.warning),
                ("danger", l.danger),
                ("info", l.info),
            ] {
                pairs.push((name, tone.fg, tone.bg));
            }
            for (name, fg, bg) in pairs {
                let ratio = contrast(fg, bg);
                assert!(ratio >= TEXT, "dark={dark} {name}: {ratio:.2}");
            }
        }
    }

    #[test]
    fn control_edges_reach_3_to_1_in_both_themes() {
        for dark in [true, false] {
            let l = lumi(dark);
            let pairs = [
                ("border_strong/bg", l.border_strong, l.bg),
                ("border_strong/surface", l.border_strong, l.surface),
                ("border_strong/raised", l.border_strong, l.raised),
                ("toggle checked edge/bg", l.accent, l.bg),
                ("toggle checked thumb/track", l.on_accent, l.accent_fill),
                ("segment pill edge/raised", l.accent, l.raised),
                ("segment pill edge/bg", l.accent, l.bg),
            ];
            for (name, edge, ground) in pairs {
                let ratio = contrast(edge, ground);
                assert!(ratio >= COMPONENT, "dark={dark} {name}: {ratio:.2}");
            }
            // The unchecked knob stands out by its fill (dark) or by its edge (light).
            let thumb =
                contrast(l.toggle_thumb, l.bg).max(contrast(l.border_strong, l.toggle_thumb));
            assert!(thumb >= COMPONENT, "dark={dark} toggle thumb: {thumb:.2}");
        }
    }
}
