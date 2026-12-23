//! The bar along the bottom: what is playing, transport, seek and volume.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState, QualityTag};

use crate::motion;
use crate::shell::{ARROWS, Shell};
use crate::theme;
use crate::widgets::{artist_of, cover, format_time};

/// Narrower than this and the quality badge goes.
const BADGE_FROM: Pixels = px(960.);

impl Shell {
    pub(crate) fn bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .filter(|_| window.viewport_size().width >= BADGE_FROM)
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
}
