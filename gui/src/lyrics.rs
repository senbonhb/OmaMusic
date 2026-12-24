//! The current song's words, with the line being sung kept in the middle.

use std::time::{Duration, Instant};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::{Command, Lyrics, LyricsLine, PlaybackState};

use crate::settings;
use crate::store::{self, Changed, Store};
use crate::theme;
use crate::widgets::empty;

/// A line lights slightly early, which reads as on time.
const LEAD_MS: u64 = 200;
/// How long the view takes to move on to the next line, and the line to grow.
const GLIDE: Duration = Duration::from_millis(480);
/// Text sizes of a waiting line and the line being sung.
const SIZE: f32 = 22.;
const SUNG: f32 = 27.;
/// After the listener scrolls, how long before the view follows the song again.
const HANDS_OFF: Duration = Duration::from_secs(4);

pub struct LyricsView {
    store: Entity<Store>,
    /// Nothing is asked for, or sent anywhere, while the words are not on screen.
    shown: bool,
    online: bool,
    /// The song the words below were asked for, and whether online.
    asked: Option<(String, bool)>,
    words: Option<Result<Lyrics, String>>,
    active: Option<usize>,
    /// The line that was being sung before, which is still settling back.
    last: Option<usize>,
    scroll: ScrollHandle,
    /// The line to follow has moved.
    recenter: bool,
    /// The move towards it: when it began and from where.
    glide: Option<(Instant, Pixels)>,
    held_until: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

impl LyricsView {
    pub fn new(store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, _, event, cx| {
                if matches!(event, Changed::Player) {
                    this.follow(cx);
                }
            }),
            cx.observe_window_bounds(window, |this: &mut Self, _, cx| {
                this.recenter = true;
                cx.notify();
            }),
        ];
        Self {
            store: store.clone(),
            shown: false,
            online: !settings::is_set(settings::LYRICS_OFFLINE),
            asked: None,
            words: None,
            active: None,
            last: None,
            scroll: ScrollHandle::new(),
            recenter: true,
            glide: None,
            held_until: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            self.recenter = true;
            self.follow(cx);
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let state = &self.store.read(cx).state;
        let position = state.position_ms + LEAD_MS;
        let track = state.track.as_ref().filter(|_| state.state != PlaybackState::Stopped);
        let Some(path) = track.map(|track| track.path.clone()) else { return };
        let wanted = (path, self.online);
        if self.asked.as_ref() != Some(&wanted) {
            self.asked = Some(wanted);
            self.words = None;
            self.active = None;
            self.last = None;
            self.glide = None;
            self.held_until = None;
            self.recenter = true;
            self.ask(cx);
            cx.notify();
        }
        let active = self.lines().iter().rposition(|line| line.at_ms.is_some_and(|at| at <= position));
        if self.active != active {
            self.last = self.active;
            self.glide = None;
            self.active = active;
            self.recenter = true;
            cx.notify();
        }
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = self.asked.clone() else { return };
        let reply = self.store.read(cx).ask(Command::Lyrics { online: asked.1 }, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                // Another song may have started meanwhile.
                if this.asked.as_ref() != Some(&asked) {
                    return;
                }
                this.words = match reply {
                    Ok(response) => match response.lyrics {
                        Some(lyrics) if lyrics.path == asked.0 => Some(Ok(lyrics)),
                        _ if !response.ok => {
                            Some(Err(response.message.unwrap_or_else(|| "Could not get lyrics.".into())))
                        }
                        _ => return,
                    },
                    Err(problem) => Some(Err(problem)),
                };
                this.recenter = true;
                this.scroll.set_offset(Point::default());
                this.follow(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn lines(&self) -> &[LyricsLine] {
        match &self.words {
            Some(Ok(lyrics)) => &lyrics.lines,
            _ => &[],
        }
    }

    fn set_online(&mut self, online: bool, cx: &mut Context<Self>) {
        settings::set(settings::LYRICS_OFFLINE, !online);
        self.online = online;
        self.follow(cx);
        cx.notify();
    }

    /// The listener is scrolling: leave the view where they put it for a while.
    fn hold(&mut self, cx: &mut Context<Self>) {
        self.held_until = Some(Instant::now() + HANDS_OFF);
        self.glide = None;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HANDS_OFF).await;
            let _ = this.update(cx, |this, cx| {
                if this.held_until.is_some_and(|until| until <= Instant::now()) {
                    this.held_until = None;
                    this.recenter = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Moves the active line to the middle, a frame at a time, once it has been laid out.
    fn center(&mut self, window: &mut Window, cx: &App) {
        if !self.recenter || self.held_until.is_some() {
            return;
        }
        // The spacer above the lines is child 0.
        let line = self.active.unwrap_or(0) + 1;
        let view = self.scroll.bounds();
        let Some(bounds) = self.scroll.bounds_for_item(line).filter(|_| view.size.height > Pixels::ZERO) else {
            window.request_animation_frame();
            return;
        };
        let target = (view.center().y - bounds.center().y).min(Pixels::ZERO);
        let (since, from) = *self.glide.get_or_insert_with(|| (Instant::now(), self.scroll.offset().y));
        let t = if cx.reduce_motion() { 1. } else { (since.elapsed().as_secs_f32() / GLIDE.as_secs_f32()).min(1.) };
        // Ease out: quick away, gentle to rest.
        let eased = 1. - (1. - t).powi(3);
        // The line grows on the way, so where it is going is read afresh each frame.
        self.scroll.set_offset(point(Pixels::ZERO, from + (target - from) * eased));
        if t < 1. {
            window.request_animation_frame();
        } else {
            self.glide = None;
            self.recenter = false;
        }
    }

    /// One line. The sung one grows and brightens; the rest fade with their distance from it.
    fn line(&self, at: usize, line: &LyricsLine, cx: &mut Context<Self>) -> AnyElement {
        let text = if line.text.is_empty() { "♪".into() } else { line.text.clone() };
        let row =
            div().flex_none().font_family(theme::DISPLAY).font_weight(FontWeight::BOLD).line_height(relative(1.3));
        let Some(position_ms) = line.at_ms else {
            return row.text_size(px(SIZE)).child(text).into_any_element();
        };
        let store = self.store.clone();
        let foreground = cx.theme().foreground;
        let dimmed = |from: Option<usize>| match from.map(|from| from.abs_diff(at)) {
            Some(0) => 1.,
            Some(1) => 0.55,
            Some(2) => 0.42,
            _ => 0.3,
        };
        let (sung, was) = (self.active == Some(at), self.last == Some(at));
        let (now, before) = (dimmed(self.active), dimmed(self.last));
        let (size_now, size_before) = (if sung { SUNG } else { SIZE }, if was { SUNG } else { SIZE });
        // Named for the active line, so every change of it plays once. The click target around
        // it keeps its own name, so a click is not lost when the line moves on.
        let turn = self.active.map_or(0, |active| active + 1);
        let animation = Animation::new(GLIDE).with_easing(ease_out_quint());
        let words = row.group_hover("lyric", move |style| style.text_color(foreground)).child(text).with_animation(
            ElementId::Name(format!("line-{at}-{turn}").into()),
            animation,
            move |words, t| {
                let size = size_before + (size_now - size_before) * t;
                // Smaller lines are kept narrower in step, so none rewraps as it grows.
                words
                    .text_size(px(size))
                    .pr(relative(1. - size / SUNG))
                    .text_color(foreground.opacity(before + (now - before) * t))
            },
        );
        div()
            .id(("line", at))
            .group("lyric")
            .flex_none()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.held_until = None;
                store::send(&store, Command::Seek { position_ms }, cx);
            }))
            .child(words)
            .into_any_element()
    }
}

impl Render for LyricsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let timed = self.lines().first().is_some_and(|line| line.at_ms.is_some());
        if timed {
            self.center(window, cx);
        }
        let message = match &self.words {
            None => Some("Looking for lyrics…".to_string()),
            Some(Err(problem)) => Some(problem.clone()),
            Some(Ok(lyrics)) if lyrics.instrumental => Some("Instrumental".into()),
            Some(Ok(lyrics)) if lyrics.lines.is_empty() => {
                Some(if self.online { "No lyrics found.".into() } else { "No lyrics saved for this song.".into() })
            }
            Some(Ok(_)) => None,
        };
        let soft = cx.theme().foreground.opacity(0.6);
        // Room for the first and last lines to reach the middle.
        let room = || div().flex_none().h(window.viewport_size().height * 0.3);

        let body = match message {
            Some(message) => empty(message, cx).text_color(soft).flex_1().into_any_element(),
            None => {
                let (top, bottom) = (room(), room());
                let lines: Vec<AnyElement> =
                    self.lines().to_vec().iter().enumerate().map(|(at, line)| self.line(at, line, cx)).collect();
                let lines = v_flex()
                    .id("lyric-lines")
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|this, _, _, cx| this.hold(cx)))
                    .when(timed, |this| this.child(top))
                    .children(lines)
                    .when(timed, |this| this.child(bottom));
                lines.into_any_element()
            }
        };

        v_flex()
            .size_full()
            .gap_2()
            .child(body)
            .child(
                Checkbox::new("lyrics-online")
                    .label("Search LRCLIB online")
                    .checked(self.online)
                    .on_change(cx.listener(|this, online: &bool, _, cx| this.set_online(*online, cx))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(soft)
                    .child("Online search sends the song’s title, artist, album and length to lrclib.net."),
            )
    }
}
