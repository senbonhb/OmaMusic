//! The window: the track table above the player bar.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::table::{DataTable, TableEvent, TableState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState, PlayerState};

use crate::daemon::{self, Update};
use crate::tracks::{Tracks, artist_of, cover, format_time};

actions!(omamusic, [Toggle, Previous, Next, SeekBack, SeekForward, PlaySelected]);

const CONTEXT: &str = "Player";
const SEEK_STEP_MS: u64 = 5_000;

pub fn bind_keys(cx: &mut App) {
    // Bound for the table too: its own left and right would otherwise take the keys.
    for context in [CONTEXT, "DataTable"] {
        cx.bind_keys([
            KeyBinding::new("space", Toggle, Some(context)),
            KeyBinding::new("ctrl-left", Previous, Some(context)),
            KeyBinding::new("ctrl-right", Next, Some(context)),
            KeyBinding::new("left", SeekBack, Some(context)),
            KeyBinding::new("right", SeekForward, Some(context)),
            KeyBinding::new("enter", PlaySelected, Some(context)),
        ]);
    }
}

pub struct Player {
    state: PlayerState,
    connected: bool,
    /// The library revision the table shows.
    library_rev: Option<u64>,
    table: Entity<TableState<Tracks>>,
    seek: Entity<SliderState>,
    volume: Entity<SliderState>,
    /// The seek thumb follows the pointer, not the audio, while it is held.
    dragging: bool,
    problem: Option<String>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Player {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let table = cx.new(|cx| {
            TableState::new(Tracks::default(), window, cx).col_selectable(false).col_movable(false).sortable(false)
        });
        let seek = cx.new(|_| SliderState::new().min(0.).max(1.));
        let volume = cx.new(|_| SliderState::new().min(0.).max(100.));

        let subscriptions = vec![
            cx.subscribe(&table, |this: &mut Self, _, event, cx| {
                if let TableEvent::DoubleClickedRow(row) = event {
                    this.play_from(*row, cx);
                }
            }),
            cx.subscribe(&seek, |this: &mut Self, _, event, cx| match event {
                SliderEvent::Change(_) => {
                    this.dragging = true;
                    cx.notify();
                }
                SliderEvent::Release(value) => {
                    this.dragging = false;
                    this.send(Command::Seek { position_ms: (value.end() * 1000.) as u64 }, cx);
                }
            }),
            cx.subscribe(&volume, |this: &mut Self, _, event, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                this.send(Command::SetVolume { volume: value.end() / 100. }, cx);
            }),
        ];

        let (updates, received) = async_channel::unbounded();
        std::thread::spawn(move || daemon::follow(updates));
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(update) = received.recv().await {
                if this.update_in(cx, |this, window, cx| this.apply(update, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // The table has the keys from the start, so arrows and Enter work without a click.
        table.focus_handle(cx).focus(window, cx);
        let resized = cx.observe_window_bounds(window, |this: &mut Self, window, cx| this.fit_columns(window, cx));
        let mut this = Self {
            state: PlayerState::default(),
            connected: false,
            library_rev: None,
            table,
            seek,
            volume,
            dragging: false,
            problem: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this._subscriptions.push(resized);
        this.fit_columns(window, cx);
        this
    }

    fn fit_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let width = window.viewport_size().width;
        self.table.update(cx, |table, cx| {
            if table.delegate().width != width {
                table.delegate_mut().width = width;
                table.refresh(cx);
            }
        });
    }

    fn apply(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Quit => cx.quit(),
            Update::Gone => {
                // A restarted daemon counts revisions from scratch.
                self.connected = false;
                self.library_rev = None;
                self.state = PlayerState::default();
            }
            Update::State(mut state) => {
                if state.queue.is_empty() && state.queue_rev == self.state.queue_rev {
                    state.queue = std::mem::take(&mut self.state.queue);
                }
                let path = |state: &PlayerState| state.track.as_ref().map(|track| track.path.clone());
                let moved = state.position_ms != self.state.position_ms || path(&state) != path(&self.state);
                let duration = state.track.as_ref().and_then(|track| track.duration_ms).unwrap_or(0);
                if moved && !self.dragging {
                    self.seek.update(cx, |slider, cx| {
                        slider.set_max((duration as f32 / 1000.).max(1.), window, cx);
                        slider.set_value(state.position_ms as f32 / 1000., window, cx);
                    });
                }
                self.volume.update(cx, |slider, cx| slider.set_value((state.volume * 100.).round(), window, cx));

                let current = path(&state).filter(|_| state.state != PlaybackState::Stopped);
                let playing = state.state == PlaybackState::Playing;
                self.table.update(cx, |table, cx| {
                    let rows = table.delegate_mut();
                    if rows.current != current || rows.playing != playing {
                        rows.current = current;
                        rows.playing = playing;
                        cx.notify();
                    }
                });

                if self.library_rev != Some(state.library_rev) {
                    self.library_rev = Some(state.library_rev);
                    self.load_library(cx);
                }
                self.connected = true;
                self.state = *state;
            }
        }
        cx.notify();
    }

    fn load_library(&mut self, cx: &mut Context<Self>) {
        let reply = cx.background_executor().spawn(async { daemon::request(&Command::Library) });
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Ok(response) => {
                        if let Some(library) = response.library {
                            this.table.update(cx, |table, cx| {
                                table.delegate_mut().rows = library.tracks;
                                table.refresh(cx);
                            });
                        }
                    }
                    Err(problem) => this.problem = Some(problem),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        let reply = cx.background_executor().spawn(async move { daemon::request(&command) });
        cx.spawn(async move |this, cx| {
            // A refusal carries its reason; success clears the last one.
            let problem = match reply.await {
                Ok(response) => response.message.filter(|_| !response.ok),
                Err(problem) => Some(problem),
            };
            let _ = this.update(cx, |this, cx| {
                this.problem = problem;
                cx.notify();
            });
        })
        .detach();
    }

    fn play_from(&mut self, start: usize, cx: &mut Context<Self>) {
        let ids = self.table.read(cx).delegate().rows.iter().map(|track| track.id).collect();
        self.send(Command::PlayTracks { ids, start }, cx);
    }

    fn seek_by(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.state.state == PlaybackState::Stopped {
            return;
        }
        let position = self.state.position_ms;
        let position_ms = if forward { position + SEEK_STEP_MS } else { position.saturating_sub(SEEK_STEP_MS) };
        self.send(Command::Seek { position_ms }, cx);
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let track = self.state.track.as_ref();
        let empty = self.state.queue.is_empty();
        let playing = self.state.state == PlaybackState::Playing;
        let position =
            if self.dragging { (self.seek.read(cx).value().end() * 1000.) as u64 } else { self.state.position_ms };
        let muted = cx.theme().muted_foreground;

        let now = h_flex().w_1_4().min_w_0().gap_3().child(cover(track, px(48.), cx)).child(
            v_flex()
                .min_w_0()
                .text_sm()
                .child(
                    div()
                        .truncate()
                        .child(track.map_or_else(|| "Nothing playing".to_string(), |track| track.title.clone())),
                )
                .child(div().truncate().text_xs().text_color(muted).child(track.map(artist_of).unwrap_or_default())),
        );

        let controls = h_flex()
            .justify_center()
            .gap_2()
            .child(
                Button::new("previous")
                    .ghost()
                    .icon(IconName::SkipBack)
                    .tooltip("Previous (Ctrl+←)")
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| this.send(Command::Prev, cx))),
            )
            .child(
                Button::new("toggle")
                    .primary()
                    .icon(if playing { IconName::Pause } else { IconName::Play })
                    .tooltip(if playing { "Pause (Space)" } else { "Play (Space)" })
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| this.send(Command::Toggle, cx))),
            )
            .child(
                Button::new("next")
                    .ghost()
                    .icon(IconName::SkipForward)
                    .tooltip("Next (Ctrl+→)")
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| this.send(Command::Next, cx))),
            );

        let seek = h_flex()
            .gap_3()
            .text_xs()
            .text_color(muted)
            .child(format_time(Some(position)))
            .child(
                div().flex_1().child(
                    Slider::new(&self.seek)
                        .accessibility_label("Seek")
                        .disabled(self.state.state == PlaybackState::Stopped),
                ),
            )
            .child(format_time(track.and_then(|track| track.duration_ms)));

        let side = h_flex()
            .pr_2()
            .w_1_4()
            .justify_end()
            .gap_3()
            .child(Checkbox::new("bit-perfect").label("Bit-perfect").checked(self.state.bit_perfect).on_change(
                cx.listener(|this, enabled: &bool, _, cx| this.send(Command::SetBitPerfect { enabled: *enabled }, cx)),
            ))
            .child(Icon::new(IconName::Volume2).text_color(muted))
            .child(
                div()
                    .w_24()
                    .child(Slider::new(&self.volume).accessibility_label("Volume").disabled(self.state.bit_perfect)),
            );

        h_flex()
            .flex_none()
            .p_3()
            .gap_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(now)
            .child(v_flex().flex_1().gap_1().child(controls).child(seek))
            .child(side)
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self.problem.clone().or_else(|| self.state.error.clone());
        let status = if self.connected { problem } else { Some("Connecting to the audio daemon…".into()) };

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Toggle, _, cx| this.send(Command::Toggle, cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.send(Command::Prev, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.send(Command::Next, cx)))
            .on_action(cx.listener(|this, _: &SeekBack, _, cx| this.seek_by(false, cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| this.seek_by(true, cx)))
            .on_action(cx.listener(|this, _: &PlaySelected, _, cx| {
                if let Some(row) = this.table.read(cx).selected_row() {
                    this.play_from(row, cx);
                }
            }))
            .children(
                status.map(|status| {
                    div().flex_none().px_3().py_1().text_sm().text_color(cx.theme().danger).child(status)
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(DataTable::new(&self.table).with_size(Size::Size(px(48.))).bordered(false)),
            )
            .child(self.bar(cx))
    }
}
