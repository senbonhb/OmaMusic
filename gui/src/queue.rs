//! The Queue page: what plays next, to jump around in or take songs out of.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::table::{TableEvent, TableState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState, PlayerState};

use crate::shell::Request;
use crate::tracks::{self, Current, RowButton, Tracks, summary};

pub struct QueuePage {
    table: Entity<TableState<Tracks>>,
    /// The queue revision the table shows.
    rev: Option<u64>,
    index: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Request> for QueuePage {}

impl QueuePage {
    pub fn new(beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = cx.entity().downgrade();
        let mut delegate = Tracks::new(RowButton {
            icon: IconName::X,
            tooltip: "Remove from queue (Del)",
            act: Rc::new(move |index, cx| {
                let _ = page.update(cx, |_, cx| cx.emit(Request(Command::Remove { index })));
            }),
        });
        delegate.empty = "The queue is empty.";
        let table = tracks::table(delegate, window, cx);
        let subscriptions = vec![
            cx.subscribe(&table, |_, _, event, cx| {
                if let TableEvent::DoubleClickedRow(index) = event {
                    cx.emit(Request(Command::Jump { index: *index }));
                }
            }),
            cx.observe_window_bounds(window, move |this: &mut Self, window, cx| {
                tracks::fit_columns(&this.table, beside, window, cx)
            }),
        ];
        tracks::fit_columns(&table, beside, window, cx);
        Self { table, rev: None, index: None, _subscriptions: subscriptions }
    }

    /// Follows the daemon's queue. `state.queue` is complete here; the shell keeps it so.
    pub fn show(&mut self, state: &PlayerState, cx: &mut Context<Self>) {
        // The length as well: a queue the daemon takes with it keeps its number.
        let changed =
            self.rev != Some(state.queue_rev) || self.table.read(cx).delegate().rows.len() != state.queue.len();
        let moved = self.index != state.queue_index;
        let current = state.queue_index.filter(|_| state.state != PlaybackState::Stopped).map(Current::Row);
        let playing = state.state == PlaybackState::Playing;
        self.rev = Some(state.queue_rev);
        self.index = state.queue_index;

        self.table.update(cx, |table, cx| {
            let rows = table.delegate_mut();
            if rows.current != current || rows.playing != playing {
                rows.current = current;
                rows.playing = playing;
                cx.notify();
            }
            if changed {
                rows.rows = state.queue.clone();
                // Keeps a selection after the last row goes, so Delete can go on.
                if table.selected_row().is_some_and(|row| row >= state.queue.len()) {
                    match state.queue.len().checked_sub(1) {
                        Some(last) => table.set_selected_row(last, cx),
                        None => table.clear_selection(cx),
                    }
                }
                table.refresh(cx);
            }
            // Brings the playing song into view when it moves out of it.
            if let Some(index) = state.queue_index.filter(|_| moved)
                && !table.visible_range().rows().contains(&index)
            {
                table.scroll_to_row(index, cx);
            }
        });
        if changed {
            cx.notify();
        }
    }

    pub fn play_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.table.read(cx).selected_row() {
            cx.emit(Request(Command::Jump { index }));
        }
    }

    pub fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.table.read(cx).selected_row() {
            cx.emit(Request(Command::Remove { index }));
        }
    }

    pub fn focus_table(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.table.focus_handle(cx).focus(window, cx);
    }
}

impl Render for QueuePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = h_flex()
            .flex_none()
            .justify_between()
            .px_4()
            .py_3()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child("Queue"))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary(&self.table.read(cx).delegate().rows)),
            );

        v_flex().size_full().min_w_0().child(header).child(div().flex_1().min_h_0().child(tracks::view(&self.table)))
    }
}
