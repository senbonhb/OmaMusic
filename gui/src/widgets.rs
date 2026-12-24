//! Small pieces that more than one page shows.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::window_paddings;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::{Command, ImportStatus, Track};

use crate::art;
use crate::store::{self, Store};
use crate::theme;
use crate::track_list::TrackList;

pub fn format_time(ms: Option<u64>) -> String {
    match ms {
        Some(ms) => format!("{}:{:02}", ms / 60_000, ms / 1000 % 60),
        None => "–:––".into(),
    }
}

pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// "3 songs, 12 min".
pub fn summary(tracks: &[Track]) -> String {
    let minutes = (tracks.iter().filter_map(|t| t.duration_ms).sum::<u64>() + 30_000) / 60_000;
    format!("{}, {minutes} min", count(tracks.len(), "song"))
}

pub fn artist_of(track: &Track) -> String {
    track.artist.clone().unwrap_or_else(|| "Unknown artist".into())
}

pub fn album_of(track: &Track) -> String {
    track.album.clone().unwrap_or_else(|| "Unknown album".into())
}

/// The album art, or a note on a plain tile when there is none or it cannot be read.
pub fn cover(track: Option<&Track>, side: Pixels, round: bool, cx: &App) -> AnyElement {
    picture(track.and_then(|track| track.art_path.as_ref()), side, round, cx)
}

/// The same for a picture by its file.
pub fn picture(path: Option<&String>, side: Pixels, round: bool, cx: &App) -> AnyElement {
    let (background, foreground) = (cx.theme().muted, cx.theme().muted_foreground);
    let radius = if round { side / 2. } else { cx.theme().radius };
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
    match path {
        Some(path) => img(art::thumbnail(path.clone(), side))
            .size(side)
            .flex_none()
            .rounded(radius)
            .object_fit(ObjectFit::Cover)
            .with_fallback(placeholder)
            .into_any_element(),
        None => placeholder(),
    }
}

/// A line that stands where a list has nothing to show.
pub fn empty(text: impl Into<SharedString>, cx: &App) -> Div {
    h_flex().size_full().justify_center().p_4().text_color(cx.theme().muted_foreground).child(text.into())
}

/// Text set as a title.
pub fn display() -> Div {
    div().font_family(theme::DISPLAY).font_weight(FontWeight::BOLD)
}

/// The width inside the window: without a title bar from the desktop, the window also
/// holds its own shadow.
pub fn content_width(window: &Window) -> Pixels {
    let edges = window_paddings(window);
    window.viewport_size().width - edges.left - edges.right
}

/// A page's title, with room for its filters or buttons at the other end.
pub fn header(title: impl IntoElement) -> Div {
    h_flex()
        .flex_none()
        .justify_between()
        .gap_3()
        .px_4()
        .py_3()
        .child(display().min_w_0().truncate().text_2xl().child(title))
}

/// Play and Shuffle for the tracks of a list, read when clicked.
pub fn play_buttons(store: &Entity<Store>, list: &Entity<TrackList>, cx: &App) -> [Button; 2] {
    let none = list.read(cx).tracks(cx).is_empty();
    let button = |id: &'static str, shuffled: bool| {
        let (store, list) = (store.clone(), list.clone());
        Button::new(id).disabled(none).on_click(move |_, _, cx| {
            let mut ids = list.read(cx).ids(cx);
            if shuffled {
                fastrand::shuffle(&mut ids);
            }
            store::send(&store, Command::PlayTracks { ids, start: 0 }, cx);
        })
    };
    [
        button("play-all", false).primary().icon(IconName::Play).label("Play"),
        button("shuffle", true).outline().icon(IconName::Shuffle).label("Shuffle"),
    ]
}

/// Said wherever something can be saved from YouTube.
pub const AAC_NOTICE: &str =
    "Audio comes from YouTube as AAC, not lossless. Only save music you have the right to copy.";

/// An import's progress, or how the last one ended.
fn progress(status: &ImportStatus) -> String {
    let ImportStatus { running, name, done, total, failed, error, .. } = status;
    // Stopped before the link had been read.
    if !*running && error.is_none() && *total == 0 {
        return "Cancelled.".into();
    }
    if *running {
        return match *total {
            0 => "Reading the link…".into(),
            1 => format!("Downloading {name}…"),
            _ => format!("{name} · {done} of {total}"),
        };
    }
    if let Some(error) = error {
        return error.clone();
    }
    let saved = done.saturating_sub(failed.len() as u32);
    format!("{name}: {saved} of {total} {} in your library", if *total == 1 { "song" } else { "songs" })
}

/// The import's progress with its cancel button, and what it skipped.
pub fn import_report(store: &Entity<Store>, status: &ImportStatus, cx: &App) -> Div {
    let cancel = status.running.then(|| {
        let store = store.clone();
        Button::new("cancel-import")
            .outline()
            .label("Cancel")
            .on_click(move |_, _, cx| store::send(&store, Command::CancelImport, cx))
    });
    let skipped = status.failed.iter().map(|line| div().child(format!("Skipped {line}")));
    v_flex()
        .gap_2()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(h_flex().gap_2().child(progress(status)).children(cancel))
        .children(status.note.clone())
        .child(v_flex().id("skipped").max_h_32().overflow_y_scroll().children(skipped))
}

/// A button for something that cannot be undone: it takes a second click within three seconds.
#[derive(IntoElement)]
pub struct ConfirmButton {
    id: ElementId,
    label: &'static str,
    on_confirm: Rc<dyn Fn(&mut App)>,
}

impl ConfirmButton {
    pub fn new(id: impl Into<ElementId>, label: &'static str, on_confirm: impl Fn(&mut App) + 'static) -> Self {
        Self { id: id.into(), label, on_confirm: Rc::new(on_confirm) }
    }
}

impl RenderOnce for ConfirmButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let armed = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let is_armed = *armed.read(cx);
        let on_confirm = self.on_confirm;
        Button::new(self.id)
            .outline()
            .when(is_armed, |this| this.danger())
            .label(if is_armed { "Click again to confirm" } else { self.label })
            .on_click(move |_, _, cx| {
                if is_armed {
                    armed.update(cx, |armed, cx| {
                        *armed = false;
                        cx.notify();
                    });
                    on_confirm(cx);
                    return;
                }
                armed.update(cx, |armed, cx| {
                    *armed = true;
                    cx.notify();
                    cx.spawn(async move |armed, cx| {
                        cx.background_executor().timer(Duration::from_secs(3)).await;
                        let _ = armed.update(cx, |armed, cx| {
                            *armed = false;
                            cx.notify();
                        });
                    })
                    .detach();
                });
            })
    }
}
