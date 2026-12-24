//! The Library page: every song once, with search, a kind filter and play buttons.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;

use crate::filters::{FilterEvent, Filters};
use crate::songs::unique_songs;
use crate::store::{Changed, Store};
use crate::track_list::{Rows, TrackList};
use crate::widgets::{header, play_buttons, summary};

pub struct LibraryPage {
    store: Entity<Store>,
    filters: Entity<Filters>,
    list: Entity<TrackList>,
    /// The library has changed since the list was filled.
    stale: bool,
    _subscriptions: Vec<Subscription>,
}

impl LibraryPage {
    pub fn new(store: &Entity<Store>, beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filters = cx.new(|cx| Filters::new(true, window, cx));
        let list = cx.new(|cx| TrackList::new(store, beside, window, cx));
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, _, event, cx| {
                if matches!(event, Changed::Library) {
                    this.stale = true;
                    cx.notify();
                }
            }),
            cx.subscribe_in(&filters, window, |this: &mut Self, _, event, window, cx| match event {
                FilterEvent::Changed => this.show(true, cx),
                FilterEvent::Left => this.list.focus_handle(cx).focus(window, cx),
            }),
        ];
        Self { store: store.clone(), filters, list, stale: true, _subscriptions: subscriptions }
    }

    /// Fills the list from the library. A new search or kind starts again at the top.
    fn show(&mut self, restart: bool, cx: &mut Context<Self>) {
        self.stale = false;
        let library = self.store.read(cx).library.clone();
        let filters = self.filters.read(cx);
        let needle = filters.needle(cx);
        let songs = unique_songs(library.tracks.iter().filter(|track| filters.matches(track, &needle)));
        let empty = if library.tracks.is_empty() {
            "No music yet. Add a folder under Folders."
        } else if !library.tracks.iter().any(|track| filters.kind.holds(track)) {
            filters.kind.none_message()
        } else {
            "Nothing here."
        };
        self.list.update(cx, |list, cx| list.set(songs, Rows::Songs, empty, restart, cx));
        cx.notify();
    }

    pub fn search_handle(&self, cx: &App) -> Option<FocusHandle> {
        self.filters.read(cx).search_handle(cx)
    }
}

impl Focusable for LibraryPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.list.focus_handle(cx)
    }
}

impl Render for LibraryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stale {
            self.show(false, cx);
        }
        let total = summary(self.list.read(cx).tracks(cx));
        let toolbar = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pb_3()
            .children(play_buttons(&self.store, &self.list, cx))
            .child(div().flex_1())
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(total));

        v_flex()
            .size_full()
            .min_w_0()
            .child(header("Library").child(self.filters.clone()))
            .child(toolbar)
            .child(div().flex_1().min_h_0().child(self.list.clone()))
    }
}
