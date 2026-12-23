//! The track table that the Library and Queue pages share.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::Track;

use crate::songs::same_song;

pub fn format_time(ms: Option<u64>) -> String {
    match ms {
        Some(ms) => format!("{}:{:02}", ms / 60_000, ms / 1000 % 60),
        None => "–:––".into(),
    }
}

/// "3 songs, 12 min".
pub fn summary(tracks: &[Track]) -> String {
    let minutes = (tracks.iter().filter_map(|t| t.duration_ms).sum::<u64>() + 30_000) / 60_000;
    format!("{} {}, {minutes} min", tracks.len(), if tracks.len() == 1 { "song" } else { "songs" })
}

pub fn artist_of(track: &Track) -> String {
    track.artist.clone().unwrap_or_else(|| "Unknown artist".into())
}

/// The album art, or a note on a plain tile when there is none or it cannot be read.
pub fn cover(track: Option<&Track>, side: Pixels, cx: &App) -> AnyElement {
    let (background, foreground, radius) = (cx.theme().muted, cx.theme().muted_foreground, cx.theme().radius);
    let placeholder = move || {
        div()
            .size(side)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .bg(background)
            .text_color(foreground)
            .child(Icon::new(IconName::Music))
            .into_any_element()
    };
    match track.and_then(|track| track.art_path.as_ref()) {
        Some(path) => img(PathBuf::from(path))
            .size(side)
            .flex_none()
            .rounded(radius)
            .object_fit(ObjectFit::Cover)
            .with_fallback(placeholder)
            .into_any_element(),
        None => placeholder(),
    }
}

/// Which row stands for what is playing.
#[derive(PartialEq)]
pub enum Current {
    /// Any copy of this song: a list of songs may show a different one.
    Song(Box<Track>),
    /// One place in the queue.
    Row(usize),
}

/// Told the number of the row.
pub type RowAction = Rc<dyn Fn(usize, &mut App)>;

/// The button at the end of every row.
pub struct RowButton {
    pub icon: IconName,
    pub tooltip: &'static str,
    pub act: RowAction,
}

pub struct Tracks {
    pub rows: Vec<Track>,
    pub current: Option<Current>,
    pub playing: bool,
    /// Shown when there are no rows.
    pub empty: &'static str,
    /// Width the columns share.
    width: Pixels,
    button: RowButton,
}

impl Tracks {
    pub fn new(button: RowButton) -> Self {
        Self { rows: Vec::new(), current: None, playing: false, empty: "", width: Pixels::ZERO, button }
    }
}

/// A table over `tracks`, with nothing but rows to select.
pub fn table(tracks: Tracks, window: &mut Window, cx: &mut App) -> Entity<TableState<Tracks>> {
    cx.new(|cx| TableState::new(tracks, window, cx).col_selectable(false).col_movable(false).sortable(false))
}

pub fn view(table: &Entity<TableState<Tracks>>) -> impl IntoElement {
    DataTable::new(table).with_size(Size::Size(px(48.))).bordered(false)
}

/// Sizes the columns for a window of which `beside` is taken by what stands left of the table.
pub fn fit_columns(table: &Entity<TableState<Tracks>>, beside: Pixels, window: &Window, cx: &mut App) {
    let width = window.viewport_size().width - beside;
    table.update(cx, |table, cx| {
        if table.delegate().width != width {
            table.delegate_mut().width = width;
            table.refresh(cx);
        }
    });
}

impl TableDelegate for Tracks {
    fn columns_count(&self, _: &App) -> usize {
        5
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        // Number, time and the button are fixed; title and album split what is left,
        // leaving room for the scrollbar.
        let (index, time, button) = (px(56.), px(80.), px(52.));
        let rest = (self.width - index - time - button - px(16.)).max(px(300.));
        match col_ix {
            0 => Column::new("index", "#").width(index).movable(false),
            1 => Column::new("title", "Title").width(rest * 0.6).movable(false),
            2 => Column::new("album", "Album").width(rest * 0.4).movable(false),
            3 => Column::new("time", "Time").width(time).movable(false).text_right(),
            _ => Column::new("button", "").width(button).movable(false),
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
        let current = match &self.current {
            Some(Current::Song(playing)) => same_song(playing, track),
            Some(Current::Row(row)) => *row == row_ix,
            None => false,
        };
        let muted = cx.theme().muted_foreground;
        let accent = cx.theme().link;
        match col_ix {
            0 if current => Icon::new(if self.playing { IconName::Volume2 } else { IconName::Pause })
                .text_color(accent)
                .into_any_element(),
            0 => div().text_color(muted).child((row_ix + 1).to_string()).into_any_element(),
            1 => h_flex()
                .gap_2()
                .min_w_0()
                .child(cover(Some(track), px(32.), cx))
                .child(
                    v_flex()
                        .min_w_0()
                        .text_sm()
                        .child(
                            div()
                                .truncate()
                                .when(current, |this| this.font_weight(FontWeight::BOLD).text_color(accent))
                                .child(track.title.clone()),
                        )
                        .child(div().truncate().text_xs().text_color(muted).child(if track.has_video {
                            format!("{} · video", artist_of(track))
                        } else {
                            artist_of(track)
                        })),
                )
                .into_any_element(),
            2 => div()
                .truncate()
                .text_color(muted)
                .child(track.album.clone().unwrap_or_else(|| "Unknown album".into()))
                .into_any_element(),
            3 => div().w_full().text_right().text_color(muted).child(format_time(track.duration_ms)).into_any_element(),
            _ => {
                let act = self.button.act.clone();
                Button::new(("row-button", row_ix))
                    .ghost()
                    .icon(self.button.icon)
                    .tooltip(self.button.tooltip)
                    .on_click(move |_, _, cx| {
                        // The row underneath must not take this as a click too.
                        cx.stop_propagation();
                        act(row_ix, cx);
                    })
                    .into_any_element()
            }
        }
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        h_flex().size_full().justify_center().text_color(cx.theme().muted_foreground).child(self.empty)
    }
}
