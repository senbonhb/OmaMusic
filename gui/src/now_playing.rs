//! Now Playing: the cover, what the file is, what comes next, and the lyrics.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState, PlayerState, QualityTag, Repeat, Track};

use crate::backdrop::Backdrop;
use crate::lyrics::LyricsView;
use crate::motion;
use crate::shell::Back;
use crate::store::{self, Changed, Store};
use crate::theme;
use crate::widgets::{album_of, artist_of, cover, display, empty, format_time};

/// How many of the songs to come are listed.
const UP_NEXT: usize = 4;

pub struct Close;

pub struct NowPlaying {
    store: Entity<Store>,
    lyrics: Entity<LyricsView>,
    backdrop: Entity<Backdrop>,
    /// The listener asked for the lyrics.
    words: bool,
    open: bool,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Close> for NowPlaying {}

/// "FLAC · 24-bit · 96 kHz".
fn stream(track: &Track) -> String {
    if track.codec == "no audio" {
        return "NO AUDIO IN THIS FILE".into();
    }
    let depth = track.bit_depth.map(|depth| format!("{depth}-bit"));
    let rate = format!("{} kHz", track.sample_rate as f32 / 1000.);
    [Some(track.codec.to_uppercase()), depth, Some(rate)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

impl NowPlaying {
    pub fn new(store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lyrics = cx.new(|cx| LyricsView::new(store, window, cx));
        let backdrop = cx.new(|_| Backdrop::default());
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, _, event, cx| {
                if this.open && matches!(event, Changed::Player) {
                    this.tint(cx);
                    cx.notify();
                }
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        Self {
            store: store.clone(),
            lyrics,
            backdrop,
            words: false,
            open: false,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        let shown = open && self.words;
        self.lyrics.update(cx, |lyrics, cx| lyrics.set_shown(shown, cx));
        if open {
            self.tint(cx);
        }
        cx.notify();
    }

    /// Puts the current cover behind the view.
    fn tint(&mut self, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        let track = state.track.as_ref().filter(|_| state.state != PlaybackState::Stopped);
        let art = track.and_then(|track| track.art_path.clone());
        self.backdrop.update(cx, |backdrop, cx| backdrop.show(art, cx));
    }

    fn toggle_words(&mut self, cx: &mut Context<Self>) {
        self.words = !self.words;
        self.set_open(self.open, cx);
    }

    /// The daemon makes the sound, so a video is handed to the system's player with the song paused.
    fn open_video(&mut self, path: String, cx: &mut Context<Self>) {
        store::send(&self.store, Command::Pause, cx);
        cx.open_with_system(Path::new(&path));
    }

    fn about(&self, track: &Track, cx: &mut Context<Self>) -> Div {
        let soft = soft(cx);
        let year = track.year.filter(|year| *year > 0).map(|year| format!(" · {year}")).unwrap_or_default();
        let badge = match track.quality_tag {
            QualityTag::Lossless => "LOSSLESS",
            QualityTag::Compressed => "COMPRESSED",
        };
        let video = track.has_video.then(|| {
            let path = track.path.clone();
            Button::new("open-video")
                .outline()
                .icon(IconName::ExternalLink)
                .label("Open video")
                .on_click(cx.listener(move |this, _, _, cx| this.open_video(path.clone(), cx)))
        });
        // The words rise again with each new song; the buttons stay put.
        let words = v_flex()
            .gap_1()
            .min_w_0()
            .child(display().line_clamp(2).text_3xl().line_height(relative(1.15)).child(track.title.clone()))
            .child(div().pt_1().text_lg().font_weight(FontWeight::MEDIUM).child(artist_of(track)))
            .child(div().text_color(soft).child(format!("{}{year}", album_of(track))))
            .child(div().pt_1().text_xs().text_color(soft).font_features(theme::figures()).child(stream(track)))
            .children(
                (track.codec != "no audio").then(|| h_flex().pt_1().child(Tag::secondary().small().child(badge))),
            );
        v_flex().min_w_0().child(motion::appear(keyed("words", track), words)).child(
            h_flex().gap_2().pt_3().children(video).child(
                Button::new("lyrics")
                    .map(|button| if self.words { button.primary() } else { button.outline() })
                    .icon(IconName::MicVocal)
                    .label("Lyrics")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_words(cx))),
            ),
        )
    }

    fn up_next(&self, state: &PlayerState, cx: &App) -> Option<Div> {
        let first = state.queue_index.map_or(0, |index| index + 1);
        let (soft, lit) = (soft(cx), cx.theme().foreground.opacity(0.08));
        // With the queue repeating, its start follows its end.
        let around = if state.repeat == Repeat::All { first.saturating_sub(1) } else { 0 };
        let rows: Vec<_> = state
            .queue
            .iter()
            .enumerate()
            .skip(first)
            .chain(state.queue.iter().enumerate().take(around))
            .take(UP_NEXT)
            .map(|(index, track)| {
                let store = self.store.clone();
                let row = h_flex()
                    .id(("next", index))
                    .h_12()
                    .px_2()
                    .gap_3()
                    .rounded(cx.theme().radius)
                    .cursor_pointer()
                    .tab_index(0)
                    .hover(move |style| style.bg(lit))
                    .focus_visible(move |style| style.bg(lit))
                    .child(cover(Some(track), px(36.), false, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div().truncate().text_sm().font_weight(FontWeight::MEDIUM).child(track.title.clone()),
                            )
                            .child(div().truncate().text_xs().text_color(soft).child(artist_of(track))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(soft)
                            .font_features(theme::figures())
                            .child(format_time(track.duration_ms)),
                    )
                    .on_click(move |_, _, cx| store::send(&store, Command::Jump { index }, cx));
                // By place too: the same song may be queued twice.
                motion::appear(keyed(&format!("row-{index}"), track), div().child(row))
            })
            .collect();
        (!rows.is_empty()).then(|| {
            let label = div().px_2().pb_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(soft);
            v_flex().pt_5().child(label.child("UP NEXT")).children(rows)
        })
    }
}

/// An animation's name that changes with the song.
fn keyed(part: &str, track: &Track) -> ElementId {
    ElementId::Name(format!("{part}-{}", track.path).into())
}

/// Second-rank text that still reads over the artwork.
fn soft(cx: &App) -> Hsla {
    cx.theme().foreground.opacity(0.68)
}

impl Focusable for NowPlaying {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for NowPlaying {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.store.read(cx).state;
        let track = state.track.clone().filter(|_| state.state != PlaybackState::Stopped);
        let up_next = (!self.words).then(|| self.up_next(state, cx)).flatten();
        let viewport = window.viewport_size();

        let top = h_flex().flex_none().p_2().child(
            Button::new("close-now")
                .ghost()
                .icon(IconName::ChevronDown)
                .tooltip("Close (Esc)")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Close))),
        );

        let body = match track {
            None => empty("Nothing playing.", cx).flex_1().into_any_element(),
            Some(track) if self.words => {
                // The cover gives way to the words in a short window.
                let side = (viewport.height - px(420.)).max(px(120.)).min(px(360.));
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .justify_center()
                    .gap_8()
                    .px_8()
                    .pb_4()
                    .child(
                        v_flex()
                            .id("beside-words")
                            .overflow_y_scroll()
                            .w(side.max(px(240.)))
                            .flex_none()
                            .justify_center()
                            .gap_3()
                            .child(motion::appear(
                                keyed("art", &track),
                                div().child(cover(Some(&track), side, false, cx)),
                            ))
                            .child(self.about(&track, cx)),
                    )
                    .child(div().flex_1().min_w_0().max_w(px(640.)).child(self.lyrics.clone()))
                    .into_any_element()
            }
            Some(track) => {
                let side = (viewport.height - px(240.)).max(px(160.)).min(px(400.));
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .items_center()
                    .gap_10()
                    .px_8()
                    .pb_4()
                    .child(motion::appear(keyed("art", &track), div().child(cover(Some(&track), side, false, cx))))
                    .child(
                        v_flex()
                            .id("about")
                            .w(px(340.))
                            .max_h_full()
                            .overflow_y_scroll()
                            .child(self.about(&track, cx))
                            .children(up_next),
                    )
                    .into_any_element()
            }
        };

        v_flex()
            .size_full()
            .relative()
            .bg(cx.theme().background)
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Back, _, cx| cx.emit(Close)))
            .child(div().absolute().top_0().left_0().size_full().child(self.backdrop.clone()))
            .child(top)
            .child(body)
    }
}
