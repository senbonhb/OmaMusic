//! The table of tracks every list is shown in, and what its rows can do.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableEvent, TableState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState, QualityTag, Track};

use crate::shell::{PlaySelected, RemoveSelected};
use crate::songs::same_song;
use crate::store::{self, Changed, Store};
use crate::theme;
use crate::widgets::{album_of, artist_of, content_width, cover, format_time};

/// What a list is, which decides what its rows can do.
#[derive(Clone, PartialEq)]
pub enum Rows {
    /// Songs from the library.
    Songs,
    /// An album's songs, numbered as on the album.
    Album,
    /// Library songs, each with how often it has been played.
    Played(Vec<u32>),
    Queue,
    /// Edits are made to the whole playlist, by each row's place in it.
    Playlist {
        id: u64,
        all: Vec<u64>,
        places: Vec<usize>,
    },
}

/// Narrower than this and the album column goes.
const ALBUM_FROM: Pixels = px(560.);
const NUMBER: Pixels = px(48.);
const TIME: Pixels = px(68.);
const PLAYS: Pixels = px(88.);

pub struct Tracks {
    store: Entity<Store>,
    rows: Vec<Track>,
    kind: Rows,
    playing_track: Option<Track>,
    playing_row: Option<usize>,
    /// The queue's current entry, also while stopped.
    queue_at: Option<usize>,
    playing: bool,
    /// The Soulseek switch, which puts a share button on FLAC rows.
    sharing: bool,
    empty: &'static str,
    /// Width the columns share.
    width: Pixels,
}

impl Tracks {
    fn is_current(&self, row: usize, track: &Track) -> bool {
        match self.kind {
            Rows::Queue => self.playing_row == Some(row),
            // Another copy of the playing song counts: a list may show a different one.
            _ => self.playing_track.as_ref().is_some_and(|playing| same_song(playing, track)),
        }
    }

    fn buttons_width(&self) -> Pixels {
        match self.kind {
            Rows::Playlist { .. } => px(116.),
            _ => px(148.),
        }
    }

    /// The number, which gives way to a play button under the pointer.
    fn number(&self, row: usize, current: bool, mark: AnyElement) -> AnyElement {
        let store = self.store.clone();
        let command = match self.kind {
            _ if current => Command::Toggle,
            Rows::Queue => Command::Jump { index: row },
            _ => Command::PlayTracks { ids: self.rows.iter().map(|track| track.id).collect(), start: row },
        };
        let icon = if current && self.playing { IconName::Pause } else { IconName::Play };
        let button = Button::new(("play-row", row)).ghost().small().icon(icon).tab_stop(false);
        div()
            .group("number")
            .relative()
            .w_full()
            .child(div().group_hover("number", |style| style.opacity(0.)).child(mark))
            .child(
                div()
                    .absolute()
                    .top(px(-4.))
                    .left(px(-6.))
                    .opacity(0.)
                    .group_hover("number", |style| style.opacity(1.))
                    .child(button.on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        store::send(&store, command.clone(), cx);
                    })),
            )
            .into_any_element()
    }

    fn buttons(&self, row: usize, track: &Track) -> AnyElement {
        let store = self.store.clone();
        let button = |id: &'static str, icon: IconName, tooltip: &'static str, command: Command| {
            let store = store.clone();
            Button::new((id, row)).ghost().small().icon(icon).tooltip(tooltip).on_click(move |_, _, cx| {
                // The row underneath must not take this as a click too.
                cx.stop_propagation();
                store::send(&store, command.clone(), cx);
            })
        };
        let buttons = h_flex().gap_1().justify_end();
        match &self.kind {
            Rows::Queue => {
                let moved = |to: usize| Command::Move { from: row, to };
                let first = row == 0;
                let last = row + 1 == self.rows.len();
                // Where the song after the current one stands, once this one has left its row.
                let next = self.queue_at.map_or(0, |at| if row > at { at + 1 } else { at });
                let already = self.queue_at == Some(row) || next == row;
                buttons
                    .child(button("next", IconName::ListStart, "Play next", moved(next)).disabled(already))
                    .child(button("up", IconName::ArrowUp, "Move up", moved(row.saturating_sub(1))).disabled(first))
                    .child(button("down", IconName::ArrowDown, "Move down", moved(row + 1)).disabled(last))
                    .child(button("remove", IconName::X, "Remove from queue (Del)", Command::Remove { index: row }))
            }
            Rows::Playlist { id, all, places } => {
                let save = |track_ids| Command::SetPlaylist { id: *id, track_ids };
                let moved = |to: usize| {
                    let mut ids = all.clone();
                    let moving = ids.remove(places[row]);
                    ids.insert(places[to], moving);
                    save(ids)
                };
                let first = row == 0;
                let last = row + 1 == places.len();
                let up = if first { save(all.clone()) } else { moved(row - 1) };
                let down = if last { save(all.clone()) } else { moved(row + 1) };
                buttons
                    .child(button("up", IconName::ArrowUp, "Move up", up).disabled(first))
                    .child(button("down", IconName::ArrowDown, "Move down", down).disabled(last))
                    .child(button("remove", IconName::X, "Remove from playlist (Del)", save(without(all, places[row]))))
            }
            Rows::Songs | Rows::Album | Rows::Played(_) => {
                let id = track.id;
                let rating = track.rating;
                let lossless = track.quality_tag == QualityTag::Lossless;
                let menu_store = store.clone();
                buttons
                    .child(button("next", IconName::ListStart, "Play next", Command::PlayNext { ids: vec![id] }))
                    .child(button(
                        "queue",
                        IconName::ListPlus,
                        "Add to queue",
                        Command::EnqueueTracks { ids: vec![id] },
                    ))
                    .when(self.sharing && track.codec == "flac", |this| {
                        this.child(button("share", IconName::Share2, "Share on Soulseek", Command::Share { id }))
                    })
                    .child(
                        div().id(("more", row)).on_click(|_, _, cx| cx.stop_propagation()).child(
                            Button::new(("playlists", row))
                                .ghost()
                                .small()
                                .icon(IconName::Ellipsis)
                                .tooltip("More")
                                .dropdown_menu(move |mut menu, _, cx| {
                                    let library = menu_store.read(cx).library.clone();
                                    if lossless {
                                        let store = menu_store.clone();
                                        menu = menu
                                            .item(PopupMenuItem::new("Check quality").on_click(move |_, _, cx| {
                                                store.update(cx, |store, cx| store.check_quality(vec![id], false, cx));
                                            }))
                                            .separator();
                                    }
                                    if library.playlists.is_empty() {
                                        menu = menu.item(
                                            PopupMenuItem::new("Create a playlist under Playlists").disabled(true),
                                        );
                                    }
                                    for list in &library.playlists {
                                        let store = menu_store.clone();
                                        let list_id = list.id;
                                        let mut track_ids = list.track_ids.clone();
                                        track_ids.push(id);
                                        menu = menu.item(PopupMenuItem::new(format!("Add to {}", list.name)).on_click(
                                            move |_, _, cx| {
                                                let track_ids = track_ids.clone();
                                                let command = Command::SetPlaylist { id: list_id, track_ids };
                                                store::send(&store, command, cx);
                                            },
                                        ));
                                    }
                                    menu = menu.separator();
                                    for stars in (1..=5u8).rev() {
                                        let store = menu_store.clone();
                                        let text = format!("Rate {}", "★".repeat(stars.into()));
                                        menu = menu.item(
                                            PopupMenuItem::new(text).checked(rating == Some(stars)).on_click(
                                                move |_, _, cx| {
                                                    store::send(&store, Command::SetRating { id, stars }, cx)
                                                },
                                            ),
                                        );
                                    }
                                    let store = menu_store.clone();
                                    menu.item(PopupMenuItem::new("Clear rating").disabled(rating.is_none()).on_click(
                                        move |_, _, cx| store::send(&store, Command::SetRating { id, stars: 0 }, cx),
                                    ))
                                }),
                        ),
                    )
            }
        }
        .into_any_element()
    }
}

/// `ids` less the entry at `place`.
fn without(ids: &[u64], place: usize) -> Vec<u64> {
    ids.iter().enumerate().filter(|(at, _)| *at != place).map(|(_, id)| *id).collect()
}

/// The artist, with what else is worth knowing at a glance.
fn subtitle(track: &Track) -> String {
    let mut text = artist_of(track);
    if track.has_video {
        text.push_str(" · video");
    }
    if let Some(stars) = track.rating {
        text.push_str(" · ");
        text.push_str(&"★".repeat(stars.into()));
    }
    text
}

impl Tracks {
    /// Whether there is a column between title and time: the album, or the plays, which are
    /// what their list is for and so stay however narrow it gets.
    fn middle(&self) -> bool {
        matches!(self.kind, Rows::Played(_)) || self.width >= ALBUM_FROM
    }
}

impl TableDelegate for Tracks {
    fn columns_count(&self, _: &App) -> usize {
        if self.middle() { 5 } else { 4 }
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        // Number, time and the buttons are fixed; title and album split what is left,
        // leaving room for the scrollbar.
        let buttons = self.buttons_width();
        let rest = (self.width - NUMBER - TIME - buttons - px(16.)).max(px(200.));
        let album = self.middle();
        if let Rows::Played(_) = self.kind {
            match col_ix {
                1 => return Column::new("title", "Title").width(rest - PLAYS).movable(false),
                2 => return Column::new("plays", "Plays").width(PLAYS).movable(false),
                _ => {}
            }
        }
        match (col_ix, album) {
            (0, _) => Column::new("index", "#").width(NUMBER).movable(false),
            (1, _) => Column::new("title", "Title").width(if album { rest * 0.6 } else { rest }).movable(false),
            (2, true) => Column::new("album", "Album").width(rest * 0.4).movable(false),
            (2, false) | (3, true) => Column::new("time", "Time").width(TIME).movable(false).text_right(),
            _ => Column::new("buttons", "").width(buttons).movable(false),
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(track) = self.rows.get(row_ix) else { return div().into_any_element() };
        let current = self.is_current(row_ix, track);
        let muted = cx.theme().muted_foreground;
        let accent = cx.theme().link;
        let album = self.middle();
        if let (2, Rows::Played(plays)) = (col_ix, &self.kind) {
            let plays = plays.get(row_ix).map_or(0, |&n| n as usize);
            return div()
                .text_sm()
                .text_color(muted)
                .font_features(theme::figures())
                .child(plays.to_string())
                .into_any_element();
        }
        match (col_ix, album) {
            (0, _) => {
                let mark = if current {
                    Icon::new(if self.playing { IconName::Volume2 } else { IconName::Pause })
                        .text_color(accent)
                        .into_any_element()
                } else {
                    let number = track.track_no.filter(|no| self.kind == Rows::Album && *no > 0);
                    div()
                        .text_sm()
                        .text_color(muted)
                        .font_features(theme::figures())
                        .child(number.map_or(row_ix + 1, |no| no as usize).to_string())
                        .into_any_element()
                };
                self.number(row_ix, current, mark)
            }
            (1, _) => h_flex()
                .gap_2()
                .min_w_0()
                .child(cover(Some(track), px(32.), false, cx))
                .child(
                    v_flex()
                        .min_w_0()
                        .text_sm()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .when(current, |this| this.font_weight(FontWeight::SEMIBOLD).text_color(accent))
                                .child(track.title.clone()),
                        )
                        .child(div().truncate().text_xs().text_color(muted).child(subtitle(track))),
                )
                .into_any_element(),
            (2, true) => div().truncate().text_color(muted).child(album_of(track)).into_any_element(),
            (2, false) | (3, true) => {
                let time = div().w_full().text_right().text_sm().text_color(muted).font_features(theme::figures());
                time.child(format_time(track.duration_ms)).into_any_element()
            }
            _ => self.buttons(row_ix, track),
        }
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        h_flex().size_full().justify_center().text_color(cx.theme().muted_foreground).child(self.empty)
    }
}

pub struct TrackList {
    store: Entity<Store>,
    table: Entity<TableState<Tracks>>,
    _subscriptions: Vec<Subscription>,
}

impl TrackList {
    /// `beside` is the width of what stands left of the list.
    pub fn new(store: &Entity<Store>, beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let delegate = Tracks {
            store: store.clone(),
            rows: Vec::new(),
            kind: Rows::Songs,
            playing_track: None,
            playing_row: None,
            queue_at: None,
            playing: false,
            sharing: false,
            empty: "Nothing here.",
            width: content_width(window) - beside,
        };
        let table =
            cx.new(|cx| TableState::new(delegate, window, cx).col_selectable(false).col_movable(false).sortable(false));
        let subscriptions = vec![
            cx.subscribe(&table, |this: &mut Self, _, event, cx| {
                if let TableEvent::DoubleClickedRow(row) = event {
                    this.activate(*row, cx);
                }
            }),
            cx.subscribe(store, |this: &mut Self, _, event, cx| {
                if matches!(event, Changed::Player) {
                    this.follow(cx);
                }
            }),
            cx.observe_window_bounds(window, move |this: &mut Self, window, cx| {
                let width = content_width(window) - beside;
                this.table.update(cx, |table, cx| {
                    if table.delegate().width != width {
                        table.delegate_mut().width = width;
                        table.refresh(cx);
                    }
                });
            }),
        ];
        let mut this = Self { store: store.clone(), table, _subscriptions: subscriptions };
        this.follow(cx);
        this
    }

    /// Marks what is playing.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        let stopped = state.state == PlaybackState::Stopped;
        let track = state.track.clone().filter(|_| !stopped);
        let row = state.queue_index.filter(|_| !stopped);
        let queue_at = state.queue_index;
        let playing = state.state == PlaybackState::Playing;
        let sharing = state.discover.is_some();
        self.table.update(cx, |table, cx| {
            let rows = table.delegate_mut();
            if rows.playing_track != track
                || rows.playing_row != row
                || rows.queue_at != queue_at
                || rows.playing != playing
                || rows.sharing != sharing
            {
                rows.playing_track = track;
                rows.playing_row = row;
                rows.queue_at = queue_at;
                rows.playing = playing;
                rows.sharing = sharing;
                cx.notify();
            }
        });
    }

    /// Replaces the rows. `restart` is for a different list: it starts again at the top.
    pub fn set(&mut self, rows: Vec<Track>, kind: Rows, empty: &'static str, restart: bool, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            let length = rows.len();
            let delegate = table.delegate_mut();
            delegate.rows = rows;
            delegate.kind = kind;
            delegate.empty = empty;
            if restart {
                // The selected row would now be some other song.
                table.clear_selection(cx);
                table.scroll_to_row(0, cx);
            } else if table.selected_row().is_some_and(|row| row >= length) {
                // Keeps a selection after the last row goes, so Delete can go on.
                match length.checked_sub(1) {
                    Some(last) => table.set_selected_row(last, cx),
                    None => table.clear_selection(cx),
                }
            }
            table.refresh(cx);
        });
        cx.notify();
    }

    pub fn tracks<'a>(&self, cx: &'a App) -> &'a [Track] {
        &self.table.read(cx).delegate().rows
    }

    pub fn ids(&self, cx: &App) -> Vec<u64> {
        self.tracks(cx).iter().map(|track| track.id).collect()
    }

    /// Scrolls to a row, if it is out of sight.
    pub fn reveal(&mut self, row: usize, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            if !table.visible_range().rows().contains(&row) {
                table.scroll_to_row(row, cx);
            }
        });
    }

    /// Plays from a row: in the queue that is a jump, elsewhere the list becomes the queue.
    fn activate(&mut self, row: usize, cx: &mut Context<Self>) {
        let command = if self.table.read(cx).delegate().kind == Rows::Queue {
            Command::Jump { index: row }
        } else {
            Command::PlayTracks { ids: self.ids(cx), start: row }
        };
        store::send(&self.store, command, cx);
    }

    /// The selected row, when the keys are the table's and not one of its buttons'.
    fn selected(&self, window: &Window, cx: &App) -> Option<usize> {
        self.table.focus_handle(cx).is_focused(window).then(|| self.table.read(cx).selected_row()).flatten()
    }

    fn remove(&mut self, row: usize, cx: &mut Context<Self>) {
        let command = match &self.table.read(cx).delegate().kind {
            Rows::Queue => Command::Remove { index: row },
            Rows::Playlist { id, all, places } => match places.get(row) {
                Some(&place) => Command::SetPlaylist { id: *id, track_ids: without(all, place) },
                None => return,
            },
            Rows::Songs | Rows::Album | Rows::Played(_) => return,
        };
        store::send(&self.store, command, cx);
    }
}

impl Focusable for TrackList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for TrackList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .on_action(cx.listener(|this, _: &PlaySelected, window, cx| match this.selected(window, cx) {
                Some(row) => this.activate(row, cx),
                // Enter on a row's button presses the button.
                None => cx.propagate(),
            }))
            .on_action(cx.listener(|this, _: &RemoveSelected, window, cx| match this.selected(window, cx) {
                Some(row) => this.remove(row, cx),
                None => cx.propagate(),
            }))
            .child(DataTable::new(&self.table).with_size(Size::Size(px(48.))).bordered(false))
    }
}
