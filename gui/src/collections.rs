//! Albums, artists and playlists: a grid of them, and one opened with its songs.

use std::collections::HashMap;
use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::{Command, QualityTag, Track};

use crate::filters::{FilterEvent, Filters};
use crate::grid;
use crate::motion;
use crate::shell::Back;
use crate::songs::{Group, albums, artists};
use crate::store::{self, Changed, Store};
use crate::track_list::{Rows, TrackList};
use crate::widgets::{ConfirmButton, content_width, count, cover, display, empty, header, play_buttons, summary};

#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    Albums,
    Artists,
    Playlists,
}

/// One card, and what opening it shows.
struct Entry {
    key: String,
    title: String,
    /// The line under the title on the card.
    line: String,
    tracks: Vec<Track>,
}

pub struct CollectionPage {
    source: Source,
    store: Entity<Store>,
    filters: Entity<Filters>,
    /// The name of a playlist about to be created.
    name: Entity<InputState>,
    entries: Vec<Entry>,
    open: Option<String>,
    /// Counts moves between the grid and an entry, to start each one's motion.
    turn: usize,
    /// The library has changed since the entries were built.
    stale: bool,
    list: Entity<TrackList>,
    size: Entity<grid::SizeControl>,
    /// Keeps the grid where it was while one entry is open.
    scroll: UniformListScrollHandle,
    beside: Pixels,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl CollectionPage {
    pub fn new(
        source: Source,
        store: &Entity<Store>,
        beside: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Playlists are few and keep only the toggle.
        let filters = cx.new(|cx| Filters::new(source != Source::Playlists, window, cx));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("New playlist name"));
        let list = cx.new(|cx| TrackList::new(store, beside, window, cx));
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, _, event, cx| {
                if matches!(event, Changed::Library) {
                    this.stale = true;
                    cx.notify();
                }
            }),
            cx.subscribe_in(&filters, window, |this: &mut Self, _, event, window, cx| match event {
                FilterEvent::Changed => this.refresh(true, cx),
                FilterEvent::Left => this.take_focus(window, cx),
            }),
            cx.subscribe_in(&name, window, |this: &mut Self, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.create(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        Self {
            source,
            store: store.clone(),
            filters,
            name,
            entries: Vec::new(),
            open: None,
            turn: 0,
            stale: true,
            list,
            size: cx.new(grid::SizeControl::new),
            scroll: UniformListScrollHandle::new(),
            beside,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn title(&self) -> &'static str {
        match self.source {
            Source::Albums => "Albums",
            Source::Artists => "Artists",
            Source::Playlists => "Playlists",
        }
    }

    /// Builds the entries again from the library.
    fn refresh(&mut self, restart: bool, cx: &mut Context<Self>) {
        self.stale = false;
        let library = self.store.read(cx).library.clone();
        let filters = self.filters.read(cx);
        let needle = filters.needle(cx);
        let matching = library.tracks.iter().filter(|track| filters.matches(track, &needle));
        let entry =
            |group: Group, line: String| Entry { key: group.key, title: group.name, line, tracks: group.tracks };
        self.entries = match self.source {
            Source::Albums => albums(matching)
                .into_iter()
                .map(|group| {
                    let artist = group.artist.clone();
                    entry(group, artist)
                })
                .collect(),
            Source::Artists => artists(matching)
                .into_iter()
                .map(|group| {
                    let songs = count(group.tracks.len(), "song");
                    entry(group, songs)
                })
                .collect(),
            Source::Playlists => {
                // Every track of a list, whatever the toggle says: edits need them all.
                let by_id: HashMap<u64, &Track> = library.tracks.iter().map(|track| (track.id, track)).collect();
                library
                    .playlists
                    .iter()
                    .map(|list| {
                        let tracks: Vec<Track> =
                            list.track_ids.iter().filter_map(|id| by_id.get(id).map(|t| (*t).clone())).collect();
                        let line = count(tracks.len(), "song");
                        Entry { key: list.id.to_string(), title: list.name.clone(), line, tracks }
                    })
                    .collect()
            }
        };
        if restart {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        // A deleted playlist or a filtered-out album falls back to the grid.
        if self.chosen().is_none() {
            self.open = None;
        }
        self.show_open(restart, cx);
        cx.notify();
    }

    fn chosen(&self) -> Option<&Entry> {
        let key = self.open.as_ref()?;
        self.entries.iter().find(|entry| &entry.key == key)
    }

    /// Fills the list with the open entry's songs.
    fn show_open(&mut self, restart: bool, cx: &mut Context<Self>) {
        let Some(entry) = self.chosen() else { return };
        let kind = self.filters.read(cx).kind;
        let (rows, what, none) = match self.source {
            Source::Albums => (entry.tracks.clone(), Rows::Album, "Nothing here."),
            Source::Artists => (entry.tracks.clone(), Rows::Songs, "Nothing here."),
            Source::Playlists => {
                let all: Vec<u64> = entry.tracks.iter().map(|track| track.id).collect();
                let (places, rows): (Vec<usize>, Vec<Track>) = entry
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, track)| kind.holds(track))
                    .map(|(place, track)| (place, track.clone()))
                    .unzip();
                let none = if all.is_empty() {
                    "Empty. Add songs with the ⋯ button on any song."
                } else {
                    kind.none_message()
                };
                let id = entry.key.parse().unwrap_or_default();
                (rows, Rows::Playlist { id, all, places }, none)
            }
        };
        self.list.update(cx, |list, cx| list.set(rows, what, none, restart, cx));
    }

    fn open_entry(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open = Some(key);
        self.turn += 1;
        self.show_open(true, cx);
        self.take_focus(window, cx);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.turn += 1;
        self.take_focus(window, cx);
        cx.notify();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.name.update(cx, |input, cx| input.set_value("", window, cx));
        store::send(&self.store, Command::CreatePlaylist { name }, cx);
    }

    /// Leaves an open entry, for the search field over the grid.
    pub fn show_grid(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            self.turn += 1;
            cx.notify();
        }
    }

    pub fn search_handle(&self, cx: &App) -> Option<FocusHandle> {
        self.filters.read(cx).search_handle(cx)
    }

    fn take_focus(&self, window: &mut Window, cx: &mut App) {
        self.focus_handle(cx).focus(window, cx);
    }

    /// The header of the grid, with what acts on the whole section.
    fn grid_header(&self, cx: &mut Context<Self>) -> Div {
        let header = header(self.title());
        if self.source != Source::Playlists {
            return header.child(self.filters.clone());
        }
        let unnamed = self.name.read(cx).value().trim().is_empty();
        header.child(
            h_flex().gap_2().child(div().w_56().child(Input::new(&self.name))).child(
                Button::new("create-playlist")
                    .primary()
                    .icon(IconName::Plus)
                    .label("Create")
                    .disabled(unnamed)
                    .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
            ),
        )
    }

    /// Under the header: importing on the Playlists page, and the size of the cards.
    fn grid_tools(&self) -> Option<Div> {
        let import = (self.source == Source::Playlists).then(|| crate::transfer::button(&self.store));
        let size = (!self.entries.is_empty()).then(|| self.size.clone());
        if import.is_none() && size.is_none() {
            return None;
        }
        let row = h_flex().flex_none().gap_2().px_4().pb_3();
        Some(row.children(import).child(div().flex_1()).children(size))
    }

    fn grid(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.entries.is_empty() {
            let text = match (self.source, self.store.read(cx).library.tracks.is_empty()) {
                (Source::Playlists, _) => "No playlists yet. Name one above, or import from another player.",
                (_, true) => "No music yet. Add a folder under Folders.",
                _ => self.filters.read(cx).kind.none_message(),
            };
            return empty(text, cx).into_any_element();
        }
        let (columns, side) = grid::fit(content_width(window) - self.beside - px(32.), cx);
        let rows = self.entries.len().div_ceil(columns);
        let cards = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
            range
                .map(|row| {
                    let first = row * columns;
                    let cards: Vec<_> =
                        (first..(first + columns).min(this.entries.len())).map(|at| this.card(at, side, cx)).collect();
                    h_flex().items_start().gap(grid::GAP).px_4().pb_4().children(cards)
                })
                .collect::<Vec<_>>()
        });
        uniform_list("grid", rows, cards).track_scroll(&self.scroll).size_full().into_any_element()
    }

    fn card(&self, at: usize, side: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let entry = &self.entries[at];
        let art = entry.tracks.iter().find(|track| track.art_path.is_some());
        let picture = cover(art, side, self.source == Source::Artists, cx);
        let key = entry.key.clone();
        grid::card(("card", at), picture, side, entry.title.clone(), entry.line.clone(), cx)
            .on_click(cx.listener(move |this, _, window, cx| this.open_entry(key.clone(), window, cx)))
    }

    /// The open entry: its picture and buttons over its songs.
    fn detail(&self, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let total = summary(self.list.read(cx).tracks(cx));
        let detail = match self.source {
            Source::Albums => {
                let year = entry.tracks.first().and_then(|track| track.year).filter(|year| *year > 0);
                let year = year.map(|year| format!("{year} · ")).unwrap_or_default();
                format!("{} · {year}{total}", entry.line)
            }
            _ => total,
        };
        let art = entry.tracks.iter().find(|track| track.art_path.is_some()).or(entry.tracks.first());
        let muted = cx.theme().muted_foreground;
        let delete = (self.source == Source::Playlists).then(|| {
            let (store, id) = (self.store.clone(), entry.key.parse().unwrap_or_default());
            ConfirmButton::new(("delete-playlist", id), "Delete playlist", move |cx| {
                store::send(&store, Command::DeletePlaylist { id }, cx);
            })
        });

        let lossless: Vec<u64> = entry
            .tracks
            .iter()
            .filter(|track| self.source == Source::Albums && track.quality_tag == QualityTag::Lossless)
            .map(|track| track.id)
            .collect();
        let check = (!lossless.is_empty()).then(|| {
            let store = self.store.clone();
            Button::new("check-album").outline().icon(IconName::ShieldCheck).label("Check quality").on_click(
                move |_, _, cx| store.update(cx, |store, cx| store.check_quality(lossless.clone(), false, cx)),
            )
        });

        let top = h_flex()
            .flex_none()
            .justify_between()
            .gap_3()
            .px_4()
            .pt_3()
            .child(
                Button::new("back")
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .label(self.title())
                    .tooltip("Back (Esc)")
                    .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
            )
            .when(self.source == Source::Playlists, |this| this.child(self.filters.clone()));

        let hero = h_flex()
            .flex_none()
            .items_end()
            .gap_4()
            .p_4()
            .child(cover(art, px(128.), self.source == Source::Artists, cx))
            .child(
                v_flex()
                    .min_w_0()
                    .gap_2()
                    .child(display().truncate().text_3xl().child(entry.title.clone()))
                    .child(div().truncate().text_sm().text_color(muted).child(detail))
                    .child(
                        h_flex()
                            .gap_2()
                            .children(play_buttons(&self.store, &self.list, cx))
                            .children(delete)
                            .children(check),
                    ),
            );

        v_flex()
            .size_full()
            .child(top)
            .child(hero)
            .child(div().flex_1().min_h_0().child(self.list.clone()))
            .into_any_element()
    }
}

impl Focusable for CollectionPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.open {
            Some(_) => self.list.focus_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl Render for CollectionPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stale {
            self.refresh(false, cx);
        }
        let body = match self.chosen() {
            Some(entry) => self.detail(entry, cx),
            None => v_flex()
                .size_full()
                .child(self.grid_header(cx))
                .children(self.grid_tools())
                .child(div().flex_1().min_h_0().child(self.grid(window, cx)))
                .into_any_element(),
        };
        div()
            .size_full()
            .min_w_0()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                if this.open.is_some() {
                    this.back(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .child(motion::page(("collection", self.turn), body))
    }
}
