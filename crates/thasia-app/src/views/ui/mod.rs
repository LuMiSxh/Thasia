//! Lumi-styled components built directly on `gpui-kit`.
//!
//! Every component is a `RenderOnce` builder that reads the active palette
//! with `cx.lumi()` when it renders, so call sites never pass colours around.
//! Builders that take children or style overrides implement `ParentElement`
//! and `Styled`; overrides are applied after the component's own styling.

/// `impl Styled` for a builder with a `style: StyleRefinement` field.
macro_rules! impl_styled {
    ($builder:ty) => {
        impl gpui_kit::Styled for $builder {
            fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
                &mut self.style
            }
        }
    };
}

/// `impl ParentElement` for a builder with a `children: Vec<AnyElement>` field.
macro_rules! impl_parent {
    ($builder:ty) => {
        impl gpui_kit::ParentElement for $builder {
            fn extend(&mut self, elements: impl IntoIterator<Item = gpui_kit::AnyElement>) {
                self.children.extend(elements);
            }
        }
    };
}

mod badge;
mod button;
mod dialog;
mod feedback;
mod input;
mod keys;
mod layout;
pub(crate) mod motion;
mod text;

pub(crate) use badge::{Badge, BadgeTone, RuntimeBadge};
pub(crate) use button::{Button, ButtonVariant, IconButton};
pub(crate) use dialog::{Dialog, DialogFocus, DialogPlacement, bind_keys as bind_dialog_keys};
pub(crate) use feedback::{Alert, EmptyState, ProgressBar};
pub(crate) use input::{InputField, SegmentedControl, Toggle};
pub(crate) use keys::{KeyHintBar, Keycap};
pub(crate) use layout::{FieldRow, IconLabel, PathDisplay, Section, Sections, Stat};
pub(crate) use text::{format_duration, format_rate, tracked_text};
