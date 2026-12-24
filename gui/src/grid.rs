//! Cards in rows: albums, artists, playlists and search results.

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

pub const GAP: Pixels = px(16.);
const NARROWEST: Pixels = px(150.);

/// How many cards fit across `width`, and how wide each is then.
pub fn fit(width: Pixels) -> (usize, Pixels) {
    let columns = ((width + GAP) / (NARROWEST + GAP)).max(1.) as usize;
    (columns, (width - GAP * (columns - 1) as f32) / columns as f32)
}

/// A square picture over two lines of text. The caller says what a click does.
pub fn card(
    id: impl Into<ElementId>,
    picture: AnyElement,
    side: Pixels,
    title: String,
    line: String,
    cx: &App,
) -> Stateful<Div> {
    let (radius, muted, focused) = (cx.theme().radius, cx.theme().muted_foreground, cx.theme().muted);
    v_flex()
        .id(id)
        .w(side)
        .flex_none()
        .gap_1()
        .rounded(radius)
        .cursor_pointer()
        .tab_index(0)
        .hover(|style| style.opacity(0.85))
        .focus_visible(move |style| style.bg(focused))
        .child(picture)
        .child(div().truncate().pt_1().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(div().truncate().text_xs().text_color(muted).child(line))
}
