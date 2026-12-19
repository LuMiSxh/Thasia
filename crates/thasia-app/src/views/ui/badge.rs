use crate::theme::{self, ActiveLumi as _};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;

/// Colour family of a [`Badge`], mirroring Anasthasia's `BadgeVariant`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BadgeTone {
    Default,
    Accent,
    /// Opaque accent fill, readable over page thumbnails.
    Solid,
    Mono,
    Success,
    Warning,
    Danger,
}

/// Lumi `<Badge>`: bold 12px label in a bordered 8px-radius chip. GPUI Kit's
/// `Tag` has no mono variant and a smaller, lighter label.
#[derive(IntoElement)]
pub(crate) struct Badge {
    tone: BadgeTone,
    content: AnyElement,
    text_size: Pixels,
}

impl Badge {
    /// A default-toned badge around `content`; pick another tone with [`Badge::tone`].
    pub(crate) fn new(content: impl IntoElement) -> Self {
        Self {
            tone: BadgeTone::Default,
            content: content.into_any_element(),
            text_size: px(12.),
        }
    }

    pub(crate) fn accent(content: impl IntoElement) -> Self {
        Self::new(content).tone(BadgeTone::Accent)
    }

    pub(crate) fn solid(content: impl IntoElement) -> Self {
        Self::new(content).tone(BadgeTone::Solid)
    }

    pub(crate) fn mono(content: impl IntoElement) -> Self {
        Self::new(content).tone(BadgeTone::Mono)
    }

    pub(crate) fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }

    /// Override the 12px label size (the page tiles use 8px).
    pub(crate) fn text_size(mut self, size: Pixels) -> Self {
        self.text_size = size;
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let (fg, bg, border) = match self.tone {
            BadgeTone::Default => (lumi.text_muted, lumi.surface, lumi.border),
            BadgeTone::Mono => (lumi.text, lumi.surface, lumi.border),
            BadgeTone::Accent => (
                lumi.accent,
                lumi.accent.opacity(0.10),
                lumi.accent.opacity(0.30),
            ),
            BadgeTone::Solid => (lumi.on_accent, lumi.accent_fill, lumi.accent_fill),
            BadgeTone::Success => (lumi.success.fg, lumi.success.bg, lumi.success.border),
            BadgeTone::Warning => (lumi.warning.fg, lumi.warning.bg, lumi.warning.border),
            BadgeTone::Danger => (lumi.danger.fg, lumi.danger.bg, lumi.danger.border),
        };
        h_flex()
            .items_center()
            .gap_1()
            .px(px(6.))
            .py(px(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(self.text_size)
            .line_height(px(16.))
            .font_weight(FontWeight::BOLD)
            .when(self.tone == BadgeTone::Mono, |badge| {
                badge.font_family(theme::MONO_FAMILY)
            })
            .child(self.content)
    }
}

/// Suwayomi runtime badge: the state as a toned label, optionally led by a server icon.
#[derive(IntoElement)]
pub(crate) struct RuntimeBadge {
    label: String,
    tone: BadgeTone,
    icon: bool,
}

impl RuntimeBadge {
    pub(crate) fn new(state: &RuntimeState) -> Self {
        let label = match state {
            RuntimeState::Ready { port } => {
                if cfg!(debug_assertions) {
                    format!("Ready:{port}")
                } else {
                    "Ready".into()
                }
            }
            RuntimeState::Starting => "Starting".into(),
            RuntimeState::NotInstalled => "Setup needed".into(),
            RuntimeState::Error { .. } => "Error".into(),
            RuntimeState::NotRunning => "Stopped".into(),
        };
        let tone = match state {
            RuntimeState::Ready { .. } => BadgeTone::Success,
            RuntimeState::Starting => BadgeTone::Warning,
            RuntimeState::Error { .. } => BadgeTone::Danger,
            RuntimeState::NotRunning | RuntimeState::NotInstalled => BadgeTone::Default,
        };
        Self {
            label,
            tone,
            icon: false,
        }
    }

    /// One sentence on what the state means for the user and what to do next.
    pub(crate) fn detail(state: &RuntimeState) -> String {
        match state {
            RuntimeState::Ready { port } => format!("Listening on port {port}."),
            RuntimeState::Starting => "Starting up. This can take a few seconds.".into(),
            RuntimeState::NotRunning => "Stopped. Start it to search catalogs.".into(),
            RuntimeState::NotInstalled => "Install Suwayomi-Server to enable Discover.".into(),
            RuntimeState::Error { .. } => "Failed to start. See the error below.".into(),
        }
    }

    /// Lead the label with the 12px server icon.
    pub(crate) fn with_icon(mut self) -> Self {
        self.icon = true;
        self
    }
}

impl RenderOnce for RuntimeBadge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        Badge::new(
            h_flex()
                .items_center()
                .gap_1()
                .when(self.icon, |this| {
                    this.child(Icon::from(IconName::Server).size(px(12.)))
                })
                .child(self.label),
        )
        .tone(self.tone)
    }
}
