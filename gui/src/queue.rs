//! The Queue page: what plays next, to jump around in or take songs out of.

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

use crate::store::{Changed, Store};
use crate::track_list::{Rows, TrackList};
use crate::widgets::{header, summary};

pub struct QueuePage {
    store: Entity<Store>,
    list: Entity<TrackList>,
    /// The queue revision the list shows.
    rev: Option<u64>,
    index: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl QueuePage {
    pub fn new(store: &Entity<Store>, beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| TrackList::new(store, beside, window, cx));
        let subscriptions = vec![cx.subscribe(store, |this: &mut Self, _, event, cx| {
            if matches!(event, Changed::Player) {
                this.follow(cx);
            }
        })];
        let mut this = Self { store: store.clone(), list, rev: None, index: None, _subscriptions: subscriptions };
        this.follow(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        let (rev, index, length) = (state.queue_rev, state.queue_index, state.queue.len());
        // The length as well: a queue the daemon takes with it keeps its number.
        if self.rev != Some(rev) || self.list.read(cx).tracks(cx).len() != length {
            let rows = self.store.read(cx).state.queue.clone();
            let first = self.rev.is_none();
            self.rev = Some(rev);
            self.list.update(cx, |list, cx| list.set(rows, Rows::Queue, "The queue is empty.", first, cx));
            cx.notify();
        }
        // Brings the playing song into view when it moves out of it.
        if self.index != index {
            self.index = index;
            if let Some(index) = index {
                self.list.update(cx, |list, cx| list.reveal(index, cx));
            }
        }
    }
}

impl Focusable for QueuePage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.list.focus_handle(cx)
    }
}

impl Render for QueuePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total = summary(self.list.read(cx).tracks(cx));
        v_flex()
            .size_full()
            .min_w_0()
            .child(header("Queue").child(div().text_sm().text_color(cx.theme().muted_foreground).child(total)))
            .child(div().flex_1().min_h_0().child(self.list.clone()))
    }
}
