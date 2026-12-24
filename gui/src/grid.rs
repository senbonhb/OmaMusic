//! Cards in rows: albums, artists, playlists and search results.

use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

use crate::settings;
use crate::shell::ARROWS;

pub const GAP: Pixels = px(16.);

/// The narrowest a card may be: the ends of the slider, its steps, and where it starts.
const SMALLEST: f32 = 110.;
const LARGEST: f32 = 310.;
const STEP: f32 = 20.;
const USUAL: f32 = 150.;

/// The chosen size, one for every grid.
struct CardSize(f32);
impl Global for CardSize {}

/// Takes up the size chosen in an earlier run.
pub fn load(cx: &mut App) {
    let size = settings::number(settings::CARD_SIZE).filter(|size| size.is_finite()).unwrap_or(USUAL);
    cx.set_global(CardSize(size.clamp(SMALLEST, LARGEST)));
}

fn chosen(cx: &App) -> f32 {
    cx.try_global::<CardSize>().map_or(USUAL, |size| size.0)
}

fn choose(size: f32, cx: &mut App) {
    let size = size.clamp(SMALLEST, LARGEST);
    if size != chosen(cx) {
        cx.set_global(CardSize(size));
        settings::set_number(settings::CARD_SIZE, size);
        cx.refresh_windows();
    }
}

/// One step larger or smaller, for the keys.
pub fn resize(steps: f32, cx: &mut App) {
    choose(chosen(cx) + steps * STEP, cx);
}

pub fn reset_size(cx: &mut App) {
    choose(USUAL, cx);
}

/// The slider over a grid that sets the size of its cards.
pub struct SizeControl {
    slider: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

impl SizeControl {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let size = chosen(cx);
        let slider = cx.new(|_| SliderState::new().min(SMALLEST).max(LARGEST).step(STEP).default_value(size));
        let subscriptions = vec![cx.subscribe(&slider, |_, _, event, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            choose(value.end(), cx);
        })];
        Self { slider, _subscriptions: subscriptions }
    }
}

impl Render for SizeControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The keys and the other grids' sliders change the size too.
        let size = chosen(cx);
        if self.slider.read(cx).value().end() != size {
            self.slider.update(cx, |slider, cx| slider.set_value(size, window, cx));
        }
        div()
            .id("card-size")
            .w_24()
            .flex_none()
            .key_context(ARROWS)
            .tooltip(|window, cx| Tooltip::new("Card size (Ctrl + and −)").build(window, cx))
            .child(Slider::new(&self.slider).accessibility_label("Card size"))
    }
}

/// How many cards fit across `width`, and how wide each is then.
pub fn fit(width: Pixels, cx: &App) -> (usize, Pixels) {
    let narrowest = px(chosen(cx));
    let columns = ((width + GAP) / (narrowest + GAP)).max(1.) as usize;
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
