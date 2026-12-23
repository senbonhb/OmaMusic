//! The Library page: every song once, with search, a kind filter and play buttons.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::{DataTable, TableEvent, TableState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, Track};

use crate::songs::unique_songs;
use crate::tracks::Tracks;

/// Something the page wants the daemon to do.
pub struct Send(pub Command);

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
    /// Width taken by what stands left of the page.
    beside: Pixels,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Send> for LibraryPage {}

impl LibraryPage {
    pub fn new(beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search  /"));
        let page = cx.entity().downgrade();
        let table = cx.new(|cx| {
            TableState::new(Tracks::new(page), window, cx).col_selectable(false).col_movable(false).sortable(false)
        });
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
            cx.observe_window_bounds(window, |this: &mut Self, window, cx| this.fit_columns(window, cx)),
        ];
        let mut this = Self { all: Vec::new(), kind: Kind::All, search, table, beside, _subscriptions: subscriptions };
        this.fit_columns(window, cx);
        this
    }

    fn fit_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let width = window.viewport_size().width - self.beside;
        self.table.update(cx, |table, cx| {
            if table.delegate().width != width {
                table.delegate_mut().width = width;
                table.refresh(cx);
            }
        });
    }

    pub fn set_library(&mut self, tracks: Vec<Track>, cx: &mut Context<Self>) {
        self.all = tracks;
        self.filter(false, cx);
    }

    pub fn set_current(&mut self, current: Option<&Track>, playing: bool, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            let rows = table.delegate_mut();
            if rows.current.as_ref() != current || rows.playing != playing {
                rows.current = current.cloned();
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
        self.table.update(cx, |table, cx| {
            table.delegate_mut().rows = songs;
            if restart {
                // The selected row would now be some other song.
                table.clear_selection(cx);
                table.scroll_to_row(0, cx);
            }
            table.refresh(cx);
        });
        cx.notify();
    }

    pub fn empty_message(&self) -> &'static str {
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
        cx.emit(Send(Command::PlayTracks { ids, start }));
    }

    pub fn play_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.table.read(cx).selected_row() {
            self.play_from(row, cx);
        }
    }

    pub fn enqueue(&mut self, id: u64, cx: &mut Context<Self>) {
        cx.emit(Send(Command::EnqueueTracks { ids: vec![id] }));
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
        let (count, minutes) = (rows.len(), (rows.iter().filter_map(|t| t.duration_ms).sum::<u64>() + 30_000) / 60_000);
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
                        cx.emit(Send(Command::PlayTracks { ids, start: 0 }));
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{count} {}, {minutes} min", if count == 1 { "song" } else { "songs" })),
            );

        v_flex().size_full().min_w_0().child(header).child(toolbar).child(
            div().flex_1().min_h_0().child(DataTable::new(&self.table).with_size(Size::Size(px(48.))).bordered(false)),
        )
    }
}
