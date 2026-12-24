//! The kind toggle and, on the pages that search, the search field.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use omamusic_protocol::Track;

use crate::shell::ARROWS;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Kind {
    #[default]
    All,
    Video,
    Flac,
}

const KINDS: [(Kind, &str); 3] = [(Kind::All, "All"), (Kind::Video, "Video"), (Kind::Flac, "FLAC")];

impl Kind {
    pub fn holds(self, track: &Track) -> bool {
        match self {
            Kind::All => true,
            Kind::Video => track.has_video,
            Kind::Flac => track.codec == "flac",
        }
    }

    /// What a list says when the toggle is what emptied it.
    pub fn none_message(self) -> &'static str {
        match self {
            Kind::All => "Nothing here.",
            Kind::Video => "No videos here.",
            Kind::Flac => "No FLAC files here.",
        }
    }
}

pub enum FilterEvent {
    Changed,
    /// Escape in the search field: the page takes the keyboard back.
    Left,
}

pub struct Filters {
    pub kind: Kind,
    search: Option<Entity<InputState>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FilterEvent> for Filters {}

impl Filters {
    pub fn new(searches: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = searches.then(|| cx.new(|cx| InputState::new(window, cx).placeholder("Search  /")));
        let subscriptions = search
            .iter()
            .map(|search| {
                cx.subscribe(search, |_: &mut Self, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.emit(FilterEvent::Changed);
                    }
                })
            })
            .collect();
        Self { kind: Kind::All, search, _subscriptions: subscriptions }
    }

    /// The search text, ready to compare.
    pub fn needle(&self, cx: &App) -> String {
        self.search.as_ref().map(|search| search.read(cx).value().trim().to_lowercase()).unwrap_or_default()
    }

    /// Whether a track passes both the toggle and the search for `needle`.
    pub fn matches(&self, track: &Track, needle: &str) -> bool {
        self.kind.holds(track)
            && (needle.is_empty()
                || [Some(&track.title), track.artist.as_ref(), track.album.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|text| text.to_lowercase().contains(needle)))
    }

    /// `None` on a page without a search field.
    pub fn search_handle(&self, cx: &App) -> Option<FocusHandle> {
        self.search.as_ref().map(|search| search.focus_handle(cx))
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = &self.search {
            search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        cx.emit(FilterEvent::Changed);
        cx.emit(FilterEvent::Left);
    }
}

impl Render for Filters {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = KINDS.iter().position(|(kind, _)| *kind == self.kind).unwrap_or(0);
        h_flex()
            .flex_none()
            .gap_3()
            .child(
                div().key_context(ARROWS).child(
                    TabBar::new("kinds")
                        .segmented()
                        .selected_index(selected)
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            this.kind = KINDS[*index].0;
                            cx.emit(FilterEvent::Changed);
                            cx.notify();
                        }))
                        .children(KINDS.map(|(_, label)| Tab::new().label(label))),
                ),
            )
            .children(self.search.as_ref().map(|search| {
                div()
                    .w_48()
                    .on_action(cx.listener(|this, _: &Escape, window, cx| this.leave(window, cx)))
                    .child(Input::new(search).prefix(Icon::new(IconName::Search)).cleanable(true))
            }))
    }
}
