//! The current song's words, with the line being sung kept in the middle.

use std::time::{Duration, Instant};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use omamusic_protocol::{Command, Lyrics, PlaybackState};

use crate::settings;
use crate::store::{self, Changed, Store};
use crate::widgets::empty;

/// A line lights slightly early, which reads as on time.
const LEAD_MS: u64 = 200;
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
    scroll: ScrollHandle,
    /// The line to follow has moved.
    recenter: bool,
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
            scroll: ScrollHandle::new(),
            recenter: true,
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
            self.held_until = None;
            self.recenter = true;
            self.ask(cx);
            cx.notify();
        }
        let active = self.lines().iter().rposition(|line| line.at_ms.is_some_and(|at| at <= position));
        if self.active != active {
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

    fn lines(&self) -> &[omamusic_protocol::LyricsLine] {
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

    /// Puts the active line in the middle, once it has been laid out.
    fn center(&mut self, window: &mut Window) {
        if !self.recenter || self.held_until.is_some() {
            return;
        }
        // The spacer above the lines is child 0.
        let line = self.active.unwrap_or(0) + 1;
        let view = self.scroll.bounds();
        match self.scroll.bounds_for_item(line) {
            Some(bounds) if view.size.height > Pixels::ZERO => {
                let y = (view.center().y - bounds.center().y).min(Pixels::ZERO);
                self.scroll.set_offset(point(Pixels::ZERO, y));
                self.recenter = false;
            }
            _ => window.request_animation_frame(),
        }
    }
}

impl Render for LyricsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let timed = self.lines().first().is_some_and(|line| line.at_ms.is_some());
        if timed {
            self.center(window);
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
        let (muted, foreground) = (cx.theme().muted_foreground, cx.theme().foreground);
        // Room for the first and last lines to reach the middle.
        let room = || div().flex_none().h(window.viewport_size().height * 0.3);

        let body = match message {
            Some(message) => empty(message, cx).flex_1().into_any_element(),
            None => {
                let lines: Vec<AnyElement> = self
                    .lines()
                    .iter()
                    .enumerate()
                    .map(|(at, line)| {
                        let text = if line.text.is_empty() { "♪".into() } else { line.text.clone() };
                        let row = div().flex_none().text_xl().font_weight(FontWeight::BOLD).child(text);
                        match line.at_ms {
                            None => row.into_any_element(),
                            Some(position_ms) => {
                                let store = self.store.clone();
                                row.id(("line", at))
                                    .cursor_pointer()
                                    .text_color(if self.active == Some(at) { foreground } else { muted })
                                    .hover(move |style| style.text_color(foreground))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.held_until = None;
                                        store::send(&store, Command::Seek { position_ms }, cx);
                                    }))
                                    .into_any_element()
                            }
                        }
                    })
                    .collect();
                v_flex()
                    .id("lyric-lines")
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|this, _, _, cx| this.hold(cx)))
                    .when(timed, |this| this.child(room()))
                    .children(lines)
                    .when(timed, |this| this.child(room()))
                    .into_any_element()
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
                    .text_color(muted)
                    .child("Online search sends the song’s title, artist, album and length to lrclib.net."),
            )
    }
}
