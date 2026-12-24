//! How things arrive and leave. gpui draws the end state at once when the system asks for
//! reduced motion, so nothing here needs to check.

use std::time::Duration;

use gpui_kit::*;

/// A page, a song's details, a notice.
pub const ARRIVE: Duration = Duration::from_millis(240);
/// Now Playing sliding over the pages, and away again.
pub const LAYER: Duration = Duration::from_millis(260);
/// One picture giving way to another.
pub const CROSSFADE: Duration = Duration::from_millis(600);

/// Fades in while rising into place. It plays again when `id` changes.
pub fn appear<E: Styled + IntoElement + 'static>(id: impl Into<ElementId>, element: E) -> AnimationElement<E> {
    let animation = Animation::new(ARRIVE).with_easing(ease_out_quint());
    element.with_animation(id, animation, |element, t| element.relative().top(px(10. * (1. - t))).opacity(t))
}

/// `appear` for something that fills its place.
pub fn page(id: impl Into<ElementId>, content: impl IntoElement) -> AnimationElement<Div> {
    appear(id, div().size_full().child(content))
}
