//! The track table: what each column of a row shows.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::Track;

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

#[derive(Default)]
pub struct Tracks {
    pub rows: Vec<Track>,
    /// Path of the song that is playing or paused.
    pub current: Option<String>,
    pub playing: bool,
    /// Width the columns share.
    pub width: Pixels,
}

impl TableDelegate for Tracks {
    fn columns_count(&self, _: &App) -> usize {
        4
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        // Number and time are fixed; title and album split what is left, leaving room for the scrollbar.
        let (index, time) = (px(56.), px(80.));
        let rest = (self.width - index - time - px(16.)).max(px(320.));
        match col_ix {
            0 => Column::new("index", "#").width(index).movable(false),
            1 => Column::new("title", "Title").width(rest * 0.6).movable(false),
            2 => Column::new("album", "Album").width(rest * 0.4).movable(false),
            _ => Column::new("time", "Time").width(time).movable(false).text_right(),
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
        let current = self.current.as_deref() == Some(track.path.as_str());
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
                        .child(div().truncate().text_xs().text_color(muted).child(artist_of(track))),
                )
                .into_any_element(),
            2 => div()
                .truncate()
                .text_color(muted)
                .child(track.album.clone().unwrap_or_else(|| "Unknown album".into()))
                .into_any_element(),
            _ => div().w_full().text_right().text_color(muted).child(format_time(track.duration_ms)).into_any_element(),
        }
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        h_flex().size_full().justify_center().text_color(cx.theme().muted_foreground).child("Nothing here.")
    }
}
