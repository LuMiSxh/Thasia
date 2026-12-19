//! Motion tokens and entrance helpers, following Anasthasia's `transitions.ts`:
//! 150/200ms, cubic ease-out, an 8px rise, never a bounce.
//!
//! GPUI renders the final frame of every `with_animation` and `with_spring`
//! when macOS "Reduce motion" is on, so call sites never check it.
//!
//! An entrance plays the first frame its element id is rendered; GPUI drops
//! the state once the element stops rendering, so the same id replays the
//! entrance the next time it appears. Key ids by what the entrance announces
//! (a route, a wizard step, a result) so ordinary re-renders do not replay it.

use std::time::Duration;

use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::*;

pub(crate) const FAST: Duration = Duration::from_millis(150);
pub(crate) const BASE: Duration = Duration::from_millis(200);
const RISE: f32 = 8.;
/// Upper bound for a staggered entrance, so a long list never trickles in.
const MAX_STAGGER: Duration = Duration::from_millis(240);
const STAGGER_STEP: Duration = Duration::from_millis(30);

/// A critically damped spring for values that move while shown (a toggle
/// thumb, a selection pill, a progress fill): it settles in about 250ms and
/// never overshoots, and retargeting mid-flight keeps its velocity.
pub(crate) fn settle() -> SpringAnimation {
    // Damping 2 * sqrt(stiffness * mass) makes the damping ratio exactly 1.
    SpringAnimation::new(SpringConfig::new(400., 40., 1.))
}

/// Fade in over [`BASE`].
pub(crate) fn fade_in<E>(element: E, id: impl Into<ElementId>) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    element.with_animation(
        id,
        Animation::new(BASE).with_easing(ease_out_cubic),
        |element, t| element.opacity(t),
    )
}

/// Fade in while rising 8px into place. Makes `element` relatively
/// positioned, so it must not be an absolutely positioned element.
pub(crate) fn rise_in<E>(element: E, id: impl Into<ElementId>) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    element.with_animation(
        id,
        Animation::new(BASE).with_easing(ease_out_cubic),
        |element, t| rise_frame(element, t),
    )
}

/// [`rise_in`] for the `index`th item of a list that appears at once, each
/// item starting [`STAGGER_STEP`] after the previous one, capped at
/// [`MAX_STAGGER`].
pub(crate) fn rise_in_staggered<E>(
    element: E,
    id: impl Into<ElementId>,
    index: usize,
) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    let delay = STAGGER_STEP
        .saturating_mul(u32::try_from(index).unwrap_or(u32::MAX))
        .min(MAX_STAGGER);
    let total = delay + BASE;
    let start = delay.as_secs_f32() / total.as_secs_f32();
    element.with_animation(
        id,
        Animation::new(total).with_easing(move |t| delayed(t, start)),
        |element, t| rise_frame(element, t),
    )
}

/// Pulse between half and full opacity every two seconds, for loading
/// placeholders and live status dots.
pub(crate) fn pulse<E>(element: E, id: impl Into<ElementId>) -> AnimationElement<E>
where
    E: IntoElement + Styled + 'static,
{
    element.with_animation(
        id,
        Animation::new(Duration::from_secs(2))
            .repeat()
            .with_easing(pulsating_between(0.5, 1.)),
        |element, opacity| element.opacity(opacity),
    )
}

fn rise_frame<E: Styled>(element: E, t: f32) -> E {
    element.opacity(t).relative().top(px(RISE * (1. - t)))
}

/// Hold at 0 until `start` (a fraction of the duration), then ease out over
/// the rest.
fn delayed(t: f32, start: f32) -> f32 {
    if t <= start {
        0.
    } else {
        ease_out_cubic((t - start) / (1. - start))
    }
}
