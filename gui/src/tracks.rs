//! The track table: what each column of a row shows.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::Track;

use crate::library::LibraryPage;
use crate::songs::same_song;

pub fn format_time(ms: Option<u64>) -> String {
    match ms {
        Some(ms) => format!("{}:{:02}", ms / 60_000, ms / 1000 % 60),
        None => "–:––".into(),
    }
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

pub struct Tracks {
    pub rows: Vec<Track>,
    /// The song that is playing or paused.
    pub current: Option<Track>,
    pub playing: bool,
    /// Width the columns share.
    pub width: Pixels,
    page: WeakEntity<LibraryPage>,
}

impl Tracks {
    pub fn new(page: WeakEntity<LibraryPage>) -> Self {
        Self { rows: Vec::new(), current: None, playing: false, width: Pixels::ZERO, page }
    }
}

impl TableDelegate for Tracks {
    fn columns_count(&self, _: &App) -> usize {
        5
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        // Number, time and the queue button are fixed; title and album split what is left,
        // leaving room for the scrollbar.
        let (index, time, add) = (px(56.), px(80.), px(52.));
        let rest = (self.width - index - time - add - px(16.)).max(px(300.));
        match col_ix {
            0 => Column::new("index", "#").width(index).movable(false),
            1 => Column::new("title", "Title").width(rest * 0.6).movable(false),
            2 => Column::new("album", "Album").width(rest * 0.4).movable(false),
            3 => Column::new("time", "Time").width(time).movable(false).text_right(),
            _ => Column::new("add", "").width(add).movable(false),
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
        // Another copy of the playing song counts: the list may show a different one.
        let current = self.current.as_ref().is_some_and(|playing| same_song(playing, track));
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
                let (id, page) = (track.id, self.page.clone());
                Button::new(("enqueue", id))
                    .ghost()
                    .icon(IconName::ListPlus)
                    .tooltip("Add to queue")
                    .on_click(move |_, _, cx| {
                        // The row underneath must not take this as a click too.
                        cx.stop_propagation();
                        let _ = page.update(cx, |page, cx| page.enqueue(id, cx));
                    })
                    .into_any_element()
            }
        }
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let message = self.page.read_with(cx, |page, _| page.empty_message()).unwrap_or_default();
        h_flex().size_full().justify_center().text_color(cx.theme().muted_foreground).child(message)
    }
}
