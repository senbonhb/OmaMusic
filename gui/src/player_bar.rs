//! The bar along the bottom: what is playing, transport, seek and volume.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState, QualityTag, Repeat};

use crate::motion;
use crate::shell::{ARROWS, Shell};
use crate::store;
use crate::theme;
use crate::widgets::{artist_of, content_width, cover, format_time};

/// Narrower than this and the quality badge goes.
const BADGE_FROM: Pixels = px(960.);

impl Shell {
    pub(crate) fn bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Built first: it borrows the context that the state below holds on to.
        let outputs = self.outputs(cx);
        let state = &self.store.read(cx).state;
        let track = state.track.as_ref();
        let empty = state.queue.is_empty();
        let playing = state.state == PlaybackState::Playing;
        let position =
            if self.dragging { (self.seek.read(cx).value().end() * 1000.) as u64 } else { state.position_ms };
        let muted = cx.theme().muted_foreground;

        // Opens Now Playing.
        let now =
            h_flex()
                .id("now-playing")
                .w_1_4()
                .min_w_0()
                .gap_3()
                .cursor_pointer()
                .tab_index(0)
                .rounded(cx.theme().radius)
                .focus_visible(|style| style.bg(cx.theme().muted))
                .on_click(cx.listener(|this, _, window, cx| this.open_now_playing(window, cx)))
                .child(motion::appear(
                    ElementId::Name(track.map(|track| track.path.clone()).unwrap_or_default().into()),
                    h_flex().min_w_0().gap_3().child(cover(track, px(48.), false, cx)).child(
                        v_flex()
                            .min_w_0()
                            .text_sm()
                            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(
                                track.map_or_else(|| "Nothing playing".to_string(), |track| track.title.clone()),
                            ))
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(track.map(artist_of).unwrap_or_default()),
                            ),
                    ),
                ));

        // A mode that is on is lit, so it can be read without the tooltip.
        let mode = |id: &'static str, icon: IconName, on: bool| {
            let color = if on { cx.theme().link } else { muted };
            Button::new(id).ghost().icon(Icon::new(icon).text_color(color)).selected(on)
        };
        let shuffled = state.shuffle;
        let (repeat_icon, repeat_tip, next_repeat) = match state.repeat {
            Repeat::Off => (IconName::Repeat, "Repeat is off", Repeat::All),
            Repeat::All => (IconName::Repeat, "Repeating the queue", Repeat::One),
            Repeat::One => (IconName::Repeat1, "Repeating this song", Repeat::Off),
        };

        let controls = h_flex()
            .justify_center()
            .gap_2()
            .child(
                mode("shuffle-mode", IconName::Shuffle, shuffled)
                    .tooltip(if shuffled { "Shuffle is on" } else { "Shuffle is off" })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.send(Command::SetShuffle { enabled: !shuffled }, cx)),
                    ),
            )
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
            )
            .child(mode("repeat-mode", repeat_icon, state.repeat != Repeat::Off).tooltip(repeat_tip).on_click(
                cx.listener(move |this, _, _, cx| this.send(Command::SetRepeat { repeat: next_repeat }, cx)),
            ));

        let seek = h_flex()
            .gap_3()
            .text_xs()
            .text_color(muted)
            .font_features(theme::figures())
            .child(format_time(Some(position)))
            .child(div().flex_1().key_context(ARROWS).child(
                Slider::new(&self.seek).accessibility_label("Seek").disabled(state.state == PlaybackState::Stopped),
            ))
            .child(format_time(track.and_then(|track| track.duration_ms)));

        // Its own width: a quarter of a narrow window would not hold these.
        let side = h_flex()
            .flex_none()
            .justify_end()
            .gap_3()
            .pr_2()
            // A narrow window has no room for it.
            .children(
                track
                    .filter(|track| state.state != PlaybackState::Stopped && track.codec != "no audio")
                    .filter(|_| content_width(window) >= BADGE_FROM)
                    .map(|track| {
                        Tag::secondary().small().child(match track.quality_tag {
                            QualityTag::Lossless => "LOSSLESS",
                            QualityTag::Compressed => "COMPRESSED",
                        })
                    }),
            )
            .child(Checkbox::new("bit-perfect").label("Bit-perfect").checked(state.bit_perfect).on_change(
                cx.listener(|this, enabled: &bool, _, cx| this.send(Command::SetBitPerfect { enabled: *enabled }, cx)),
            ))
            .child(outputs)
            .child(Icon::new(IconName::Volume2).text_color(muted))
            .child(
                div()
                    .w_24()
                    .key_context(ARROWS)
                    .child(Slider::new(&self.volume).accessibility_label("Volume").disabled(state.bit_perfect)),
            );

        h_flex()
            .flex_none()
            .p_3()
            .gap_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(now)
            .child(v_flex().flex_1().min_w_0().gap_1().child(controls).child(seek))
            .child(side)
    }

    /// The button that picks where the sound goes.
    fn outputs(&self, cx: &mut Context<Self>) -> Popover {
        let (store, shell) = (self.store.clone(), cx.entity());
        Popover::new("output")
            .anchor(Anchor::BottomRight)
            .open(self.outputs_open)
            .on_open_change(cx.listener(|this, open: &bool, _, cx| this.show_outputs(*open, cx)))
            .trigger(
                Button::new("output-device").ghost().small().icon(IconName::Speaker).tooltip("Output and levelling"),
            )
            .content(move |_, _, cx| {
                let shared = store.read(cx);
                let chosen = shared.state.device.clone();
                let row = |id: Option<String>, name: String| {
                    let (store, shell) = (store.clone(), shell.clone());
                    let on = id == chosen;
                    let key = ElementId::Name(format!("output-{}", id.as_deref().unwrap_or_default()).into());
                    Button::new(key)
                        .ghost()
                        .small()
                        .selected(on)
                        .icon(Icon::new(IconName::Check).text_color(cx.theme().link.opacity(if on { 1. } else { 0. })))
                        .label(name)
                        .on_click(move |_, _, cx| {
                            store::send(&store, Command::SetDevice { id: id.clone() }, cx);
                            shell.update(cx, |this, cx| this.show_outputs(false, cx));
                        })
                };
                let found = shared.devices.as_deref();
                let (levelling, bit_perfect) = (shared.state.levelling, shared.state.bit_perfect);
                let level = {
                    let store = store.clone();
                    Checkbox::new("levelling")
                        .label("Level volume between songs")
                        .checked(levelling)
                        .disabled(bit_perfect)
                        .on_change(move |&enabled, _, cx| store::send(&store, Command::SetLevelling { enabled }, cx))
                };
                let missing = chosen
                    .clone()
                    .filter(|id| found.is_some_and(|devices| devices.iter().all(|device| device.id != *id)));
                v_flex()
                    .id("outputs")
                    .w_80()
                    .max_h_64()
                    .overflow_y_scroll()
                    .items_start()
                    .gap_1()
                    .child(row(None, "System default".into()))
                    .children(found.unwrap_or_default().iter().map(|d| row(Some(d.id.clone()), d.name.clone())))
                    .children(missing.map(|id| row(Some(id), "Chosen device (not connected)".into())))
                    .children(found.is_none().then(|| {
                        div().px_2().text_xs().text_color(cx.theme().muted_foreground).child("Looking for devices…")
                    }))
                    .child(div().w_full().my_1().border_t_1().border_color(cx.theme().border))
                    .child(div().px_2().py_1().child(level))
                    .children(bit_perfect.then(|| {
                        let why = "Off while bit-perfect is on: the samples are not touched.";
                        div().px_2().text_xs().text_color(cx.theme().muted_foreground).child(why)
                    }))
            })
    }

    fn show_outputs(&mut self, open: bool, cx: &mut Context<Self>) {
        self.outputs_open = open;
        if open {
            self.store.update(cx, |store, cx| store.find_devices(cx));
        }
        cx.notify();
    }
}
