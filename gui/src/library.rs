//! The Library page: every song once, with search, a kind filter and play buttons.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::{TableEvent, TableState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, Track};

use crate::shell::Request;
use crate::songs::unique_songs;
use crate::tracks::{self, Current, RowButton, Tracks, summary};

#[derive(Clone, Copy, Default, PartialEq)]
enum Kind {
    #[default]
    All,
    Video,
    Flac,
}

const KINDS: [(Kind, &str); 3] = [(Kind::All, "All"), (Kind::Video, "Video"), (Kind::Flac, "FLAC")];

pub struct LibraryPage {
    /// Every track of the library, as the daemon sorts them.
    all: Vec<Track>,
    kind: Kind,
    search: Entity<InputState>,
    table: Entity<TableState<Tracks>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Request> for LibraryPage {}

impl LibraryPage {
    pub fn new(beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search  /"));
        let page = cx.entity().downgrade();
        let button = RowButton {
            icon: IconName::ListPlus,
            tooltip: "Add to queue",
            act: Rc::new(move |row, cx| {
                let _ = page.update(cx, |this: &mut Self, cx| this.enqueue(row, cx));
            }),
        };
        let table = tracks::table(Tracks::new(button), window, cx);
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this: &mut Self, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.filter(true, cx);
                }
            }),
            cx.subscribe(&table, |this: &mut Self, _, event, cx| {
                if let TableEvent::DoubleClickedRow(row) = event {
                    this.play_from(*row, cx);
                }
            }),
            cx.observe_window_bounds(window, move |this: &mut Self, window, cx| {
                tracks::fit_columns(&this.table, beside, window, cx)
            }),
        ];
        tracks::fit_columns(&table, beside, window, cx);
        Self { all: Vec::new(), kind: Kind::All, search, table, _subscriptions: subscriptions }
    }

    pub fn set_library(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        self.all = tracks;
        self.filter(false, cx);
    }

    pub fn set_current(&mut self, current: Option<&Track>, playing: bool, cx: &mut Context<Self>) {
        let current = current.map(|track| Current::Song(Box::new(track.clone())));
        self.table.update(cx, |table, cx| {
            let rows = table.delegate_mut();
            if rows.current != current || rows.playing != playing {
                rows.current = current;
                rows.playing = playing;
                cx.notify();
            }
        });
    }

    /// Fills the table from the library. A new search or kind starts again at the top.
    fn filter(&mut self, restart: bool, cx: &mut Context<Self>) {
        let needle = self.search.read(cx).value().trim().to_lowercase();
        let kind = self.kind;
        let matches = |track: &&Track| {
            let of_kind = match kind {
                Kind::All => true,
                Kind::Video => track.has_video,
                Kind::Flac => track.codec == "flac",
            };
            of_kind
                && (needle.is_empty()
                    || [Some(&track.title), track.artist.as_ref(), track.album.as_ref()]
                        .into_iter()
                        .flatten()
                        .any(|text| text.to_lowercase().contains(&needle)))
        };
        let songs = unique_songs(self.all.iter().filter(matches));
        let empty = self.empty_message();
        self.table.update(cx, |table, cx| {
            table.delegate_mut().rows = songs;
            table.delegate_mut().empty = empty;
            if restart {
                // The selected row would now be some other song.
                table.clear_selection(cx);
                table.scroll_to_row(0, cx);
            }
            table.refresh(cx);
        });
        cx.notify();
    }

    fn empty_message(&self) -> &'static str {
        if self.all.is_empty() {
            return "No music yet. Add a music folder in the current app.";
        }
        match self.kind {
            Kind::Video if !self.all.iter().any(|t| t.has_video) => "No videos here.",
            Kind::Flac if !self.all.iter().any(|t| t.codec == "flac") => "No FLAC files here.",
            _ => "Nothing here.",
        }
    }

    fn ids(&self, cx: &App) -> Vec<u64> {
        self.table.read(cx).delegate().rows.iter().map(|track| track.id).collect()
    }

    fn play_from(&mut self, start: usize, cx: &mut Context<Self>) {
        let ids = self.ids(cx);
        cx.emit(Request(Command::PlayTracks { ids, start }));
    }

    pub fn play_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.table.read(cx).selected_row() {
            self.play_from(row, cx);
        }
    }

    fn enqueue(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(track) = self.table.read(cx).delegate().rows.get(row) {
            let ids = vec![track.id];
            cx.emit(Request(Command::EnqueueTracks { ids }));
        }
    }

    pub fn focus_table(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.table.focus_handle(cx).focus(window, cx);
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.focus_handle(cx).focus(window, cx);
    }

    fn leave_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.filter(true, cx);
        self.focus_table(window, cx);
    }
}

impl Render for LibraryPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = &self.table.read(cx).delegate().rows;
        let (count, total) = (rows.len(), summary(rows));
        let selected = KINDS.iter().position(|(kind, _)| *kind == self.kind).unwrap_or(0);

        let header = h_flex()
            .flex_none()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child("Library"))
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        TabBar::new("kinds")
                            .segmented()
                            .selected_index(selected)
                            .on_click(cx.listener(|this, index: &usize, _, cx| {
                                this.kind = KINDS[*index].0;
                                this.filter(true, cx);
                            }))
                            .children(KINDS.map(|(_, label)| Tab::new().label(label))),
                    )
                    .child(
                        div()
                            .w_56()
                            .on_action(cx.listener(|this, _: &Escape, window, cx| this.leave_search(window, cx)))
                            .child(Input::new(&self.search).prefix(Icon::new(IconName::Search)).cleanable(true)),
                    ),
            );

        let toolbar = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pb_3()
            .child(
                Button::new("play-all")
                    .primary()
                    .icon(IconName::Play)
                    .label("Play")
                    .disabled(count == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.play_from(0, cx))),
            )
            .child(
                Button::new("shuffle")
                    .outline()
                    .icon(IconName::Shuffle)
                    .label("Shuffle")
                    .disabled(count == 0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let mut ids = this.ids(cx);
                        fastrand::shuffle(&mut ids);
                        cx.emit(Request(Command::PlayTracks { ids, start: 0 }));
                    })),
            )
            .child(div().flex_1())
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(total));

        v_flex()
            .size_full()
            .min_w_0()
            .child(header)
            .child(toolbar)
            .child(div().flex_1().min_h_0().child(tracks::view(&self.table)))
    }
}
