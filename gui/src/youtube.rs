//! Looking for a song on YouTube, and saving the one chosen. Discover shows this while the
//! Soulseek switch is off.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, Video};

use crate::store::{self, Store};
use crate::widgets::{AAC_NOTICE, empty, format_time, import_report};

const ROW: Pixels = px(48.);

pub struct YoutubeSearch {
    store: Entity<Store>,
    query: Entity<InputState>,
    found: Vec<Video>,
    /// Counts searches, so that a slow answer does not replace a newer one.
    asked: u64,
    searching: bool,
    /// A search has been answered.
    answered: bool,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl YoutubeSearch {
    pub fn new(store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Song or artist"));
        let subscriptions = vec![
            cx.observe(store, |_, _, cx| cx.notify()),
            cx.subscribe(&query, |this: &mut Self, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.search(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        Self {
            store: store.clone(),
            query,
            found: Vec::new(),
            asked: 0,
            searching: false,
            answered: false,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().trim().to_string();
        if query.is_empty() {
            return;
        }
        self.asked += 1;
        self.searching = true;
        let asked = self.asked;
        let reply = self.store.read(cx).ask(Command::YoutubeSearch { query }, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                this.searching = false;
                let problem = match reply {
                    Ok(response) if response.ok => {
                        this.found = response.videos.unwrap_or_default();
                        this.answered = true;
                        this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                        None
                    }
                    Ok(response) => response.message,
                    Err(problem) => Some(problem),
                };
                if let Some(problem) = problem {
                    this.store.update(cx, |store, cx| store.report(problem, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn line(&self, at: usize, busy: bool, cx: &App) -> AnyElement {
        let Some(video) = self.found.get(at) else { return div().into_any_element() };
        let muted = cx.theme().muted_foreground;
        let length = video.seconds.map(|seconds| format_time(Some(u64::from(seconds) * 1000)));
        let about = [video.channel.clone(), length].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let (store, url) = (self.store.clone(), video.url.clone());
        h_flex()
            .h(ROW)
            .w_full()
            .gap_3()
            .px_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_sm().child(video.title.clone()))
                    .child(div().truncate().text_xs().text_color(muted).child(about)),
            )
            .child(
                Button::new(("save", at))
                    .ghost()
                    .small()
                    .icon(IconName::Download)
                    .tooltip("Download")
                    .disabled(busy)
                    .on_click(move |_, _, cx| store::send(&store, Command::Import { url: url.clone() }, cx)),
            )
            .into_any_element()
    }
}

impl Render for YoutubeSearch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let status = self.store.read(cx).state.import.clone();
        // One download at a time.
        let busy = status.as_ref().is_some_and(|import| import.running);
        let blank = self.query.read(cx).value().trim().is_empty();

        let search = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .py_2()
            .child(div().flex_1().max_w(px(480.)).child(Input::new(&self.query)))
            .child(
                Button::new("youtube-search")
                    .primary()
                    .icon(IconName::Search)
                    .label("Search")
                    .disabled(blank)
                    .on_click(cx.listener(|this, _, _, cx| this.search(cx))),
            )
            .children(self.searching.then(|| div().text_sm().text_color(muted).child("Searching…")));

        let body = if self.found.is_empty() {
            let none = self.answered && !self.searching;
            div().size_full().children(none.then(|| empty("Nothing found. Try fewer words.", cx))).into_any_element()
        } else {
            let draw = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                range.map(|at| this.line(at, busy, cx)).collect::<Vec<_>>()
            });
            uniform_list("videos", self.found.len(), draw).track_scroll(&self.scroll).size_full().into_any_element()
        };

        v_flex()
            .size_full()
            .child(search)
            .child(div().flex_none().px_4().pb_2().text_xs().text_color(muted).child(AAC_NOTICE))
            .children(
                status.map(|status| div().flex_none().px_4().pb_2().child(import_report(&self.store, &status, cx))),
            )
            .child(div().flex_1().min_h_0().child(body))
    }
}
