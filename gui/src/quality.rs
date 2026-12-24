//! The quality check: whether lossless files are what they say, worst first, and one of them
//! with its reasons. Dev mode adds the numbers and a spectrogram.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use image::{Frame, Rgba, RgbaImage};
use omamusic_protocol::{Checked, Command, QualityReport, QualityTag, Spectrogram, Track};

use crate::motion;
use crate::settings;
use crate::shell::Back;
use crate::store::{Changed, Store};
use crate::widgets::{artist_of, count, display, empty, header};

const ROW: Pixels = px(48.);

/// A drawn spectrogram with its top frequency.
type Picture = (Arc<RenderImage>, u32);

pub struct QualityPage {
    store: Entity<Store>,
    results: Vec<Checked>,
    /// Whether the results have been read; until then nothing is said to be missing.
    answered: bool,
    /// Counts requests, so that an older reply does not overwrite a newer one.
    asked: usize,
    /// The revision of the results last asked for.
    revision: u64,
    /// The song whose report is showing, by id.
    open: Option<u64>,
    /// Counts moves between the list and a report, to start each one's motion.
    turn: usize,
    dev: bool,
    /// The spectrogram of a song with its top frequency; `None` where none could be drawn.
    picture: Option<(u64, Option<Picture>)>,
    /// The song whose spectrogram has been asked for.
    drawing: Option<u64>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// What a score amounts to, and the colour it is shown in.
fn verdict(score: Option<u8>, cx: &App) -> (&'static str, Hsla) {
    let theme = cx.theme();
    match score {
        None => ("Can’t tell", theme.muted_foreground),
        Some(8..) => ("Looks genuine", theme.success),
        Some(5..=7) => ("Suspicious", theme.warning),
        Some(_) => ("Likely a problem", theme.danger),
    }
}

fn marks(score: Option<u8>) -> String {
    score.map_or_else(|| "–".into(), |score| format!("{score}/10"))
}

/// The numbers behind a report.
fn facts(report: &QualityReport) -> Vec<(&'static str, String)> {
    let depth = report.bit_depth.map_or_else(|| "not stated".into(), |depth| format!("{depth} bits"));
    let edge = report.edge_hz.map_or_else(|| "none found".into(), |hz| format!("{:.1} kHz", hz as f32 / 1000.));
    let checksum = match report.checksum {
        Some(true) => "matches",
        Some(false) => "does not match",
        None => "none to compare",
    };
    vec![
        ("Sample rate", format!("{:.1} kHz", report.sample_rate as f32 / 1000.)),
        ("Stored bit depth", depth),
        ("Bits used", report.used_bits.to_string()),
        ("Sudden cut-off", edge),
        ("Checksum", checksum.into()),
    ]
}

/// From black for silence through purple and orange to pale yellow.
fn heat(value: u8) -> [u8; 3] {
    const STOPS: [(f32, [f32; 3]); 5] = [
        (0.10, [10., 10., 10.]),
        (0.35, [70., 20., 100.]),
        (0.55, [200., 50., 60.]),
        (0.70, [255., 110., 0.]),
        (0.90, [255., 235., 150.]),
    ];
    let at = f32::from(value) / 255.;
    let next = STOPS.iter().position(|stop| stop.0 >= at).unwrap_or(STOPS.len() - 1);
    let (from, low) = STOPS[next.saturating_sub(1)];
    let (to, high) = STOPS[next];
    let along = if to > from { ((at - from) / (to - from)).clamp(0., 1.) } else { 0. };
    std::array::from_fn(|c| (low[c] + (high[c] - low[c]) * along) as u8)
}

/// Time runs left to right and frequency upwards.
fn draw(spectrogram: &Spectrogram) -> Option<RenderImage> {
    let Spectrogram { columns, rows, values, .. } = spectrogram;
    if values.is_empty() || values.len() != (*columns * *rows) as usize {
        return None;
    }
    let image = RgbaImage::from_fn(*columns, *rows, |x, y| {
        let [r, g, b] = heat(values[(x * rows + (rows - 1 - y)) as usize]);
        // gpui wants blue first.
        Rgba([b, g, r, 255])
    });
    Some(RenderImage::new(vec![Frame::new(image)]))
}

impl QualityPage {
    pub fn new(store: &Entity<Store>, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![cx.subscribe(store, |this: &mut Self, store, event, cx| match event {
            Changed::Player => {
                let revision = store.read(cx).state.quality.as_ref().map_or(0, |quality| quality.revision);
                if revision != this.revision {
                    this.revision = revision;
                    this.load(cx);
                }
                cx.notify();
            }
            Changed::Library => cx.notify(),
            Changed::ShowQuality(id) => {
                this.show(*id, cx);
                this.load(cx);
            }
        })];
        Self {
            store: store.clone(),
            results: Vec::new(),
            answered: false,
            asked: 0,
            revision: 0,
            open: None,
            turn: 0,
            dev: settings::is_set(settings::DEV_MODE),
            picture: None,
            drawing: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let asked = self.asked;
        let reply = self.store.read(cx).ask(Command::QualityResults, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| match reply {
                _ if this.asked != asked => {}
                Ok(response) if response.ok => {
                    this.answered = true;
                    this.results = response.quality.unwrap_or_default();
                    // The worst first, and those that cannot be told last.
                    this.results.sort_by_key(|checked| checked.report.score.unwrap_or(u8::MAX));
                    cx.notify();
                }
                Ok(response) => this.report(response.message, cx),
                Err(problem) => this.report(Some(problem), cx),
            });
        })
        .detach();
    }

    fn report(&mut self, problem: Option<String>, cx: &mut Context<Self>) {
        if let Some(problem) = problem {
            self.store.update(cx, |store, cx| store.report(problem, cx));
        }
    }

    fn show(&mut self, open: Option<u64>, cx: &mut Context<Self>) {
        if self.open != open {
            self.turn += 1;
        }
        self.open = open;
        cx.notify();
    }

    fn set_dev(&mut self, dev: bool, cx: &mut Context<Self>) {
        settings::set(settings::DEV_MODE, dev);
        self.dev = dev;
        cx.notify();
    }

    fn forget_picture(&mut self, cx: &mut Context<Self>) {
        if let Some((_, Some((image, _)))) = self.picture.take() {
            cx.drop_image(image, None);
        }
    }

    /// Asks for the spectrogram of the open song, once.
    fn want_picture(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.drawing == Some(id) || self.picture.as_ref().is_some_and(|(drawn, _)| *drawn == id) {
            return;
        }
        self.drawing = Some(id);
        let reply = self.store.read(cx).ask(Command::Spectrogram { id }, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                // Another song has been opened meanwhile.
                if this.drawing != Some(id) {
                    return;
                }
                let spectrogram = match reply {
                    Ok(response) if response.ok => response.spectrogram,
                    Ok(response) => {
                        this.report(response.message, cx);
                        None
                    }
                    Err(problem) => {
                        this.report(Some(problem), cx);
                        None
                    }
                };
                let drawn = spectrogram.and_then(|s| Some((Arc::new(draw(&s)?), s.max_hz)));
                this.forget_picture(cx);
                this.picture = Some((id, drawn));
                this.drawing = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn line(&self, checked: &Checked, track: &Track, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let (word, color) = verdict(checked.report.score, cx);
        let (id, focused) = (checked.track_id, cx.theme().muted);
        h_flex()
            .id(("checked", id as usize))
            .h(ROW)
            .w_full()
            .gap_3()
            .px_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .cursor_pointer()
            .tab_index(0)
            .focus_visible(move |style| style.bg(focused))
            .child(
                div()
                    .w_12()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(marks(checked.report.score)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_sm().child(track.title.clone()))
                    .child(div().truncate().text_xs().text_color(muted).child(artist_of(track))),
            )
            .child(div().flex_none().text_sm().text_color(color).child(word))
            .on_click(cx.listener(move |this, _, _, cx| this.show(Some(id), cx)))
            .into_any_element()
    }

    fn list(&self, rows: Vec<(Checked, Track)>, cx: &mut Context<Self>) -> Div {
        let status = self.store.read(cx).state.quality.clone();
        let running = status.as_ref().filter(|status| status.running);
        let muted = cx.theme().muted_foreground;
        let suspect = rows.iter().filter(|(checked, _)| checked.report.score.is_some_and(|score| score < 8)).count();
        let summary = format!("{} checked · {suspect} to look at", count(rows.len(), "song"));

        let toolbar = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pb_3()
            .child(
                Button::new("check-all")
                    .primary()
                    .icon(IconName::Search)
                    .label("Check all lossless songs")
                    .disabled(running.is_some())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |store, cx| store.check_quality(Vec::new(), false, cx));
                    })),
            )
            .children(running.map(|status| {
                let text = format!("Checking {} of {}…", status.done + 1, status.total);
                h_flex().gap_2().child(div().text_sm().text_color(muted).child(text)).child(
                    Button::new("cancel-check").outline().label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |store, cx| store.send(Command::CancelQuality, cx));
                    })),
                )
            }))
            .child(div().flex_1())
            .children((!rows.is_empty()).then(|| div().text_sm().text_color(muted).child(summary)));

        let body = if rows.is_empty() {
            let text = "Nothing checked yet. Check your library here, or one song with its ⋯ button.";
            div().size_full().children(self.answered.then(|| empty(text, cx))).into_any_element()
        } else {
            let length = rows.len();
            let draw = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                range
                    .filter_map(|at| rows.get(at))
                    .map(|(checked, track)| this.line(checked, track, cx))
                    .collect::<Vec<_>>()
            });
            uniform_list("checked", length, draw).track_scroll(&self.scroll).size_full().into_any_element()
        };
        v_flex().size_full().child(toolbar).child(div().flex_1().min_h_0().child(body))
    }

    fn detail(&mut self, id: u64, checked: Option<Checked>, track: Track, cx: &mut Context<Self>) -> Stateful<Div> {
        if self.dev && checked.is_some() {
            self.want_picture(id, cx);
        }
        let muted = cx.theme().muted_foreground;
        let back = h_flex().flex_none().px_4().pb_2().child(
            Button::new("all-checked")
                .ghost()
                .icon(IconName::ArrowLeft)
                .label("All checked songs")
                .tooltip("Back (Esc)")
                .on_click(cx.listener(|this, _, _, cx| this.show(None, cx))),
        );
        let album = track.album.as_ref().map(|album| format!(" · {album}")).unwrap_or_default();
        let top = v_flex()
            .child(display().truncate().text_3xl().child(track.title.clone()))
            .child(div().truncate().text_sm().text_color(muted).child(format!("{}{album}", artist_of(&track))));
        let page = v_flex().id("report").size_full().overflow_y_scroll().px_4().pb_4().gap_4().child(top);
        let running = self.store.read(cx).state.quality.as_ref().is_some_and(|quality| quality.running);
        let label = match &checked {
            _ if running => "Checking…",
            Some(_) => "Check again",
            None => "Check",
        };
        let again = Button::new("check-again").outline().label(label).disabled(running).on_click(cx.listener(
            move |this, _, _, cx| {
                this.forget_picture(cx);
                this.drawing = None;
                this.store.update(cx, |store, cx| store.check_quality(vec![id], true, cx));
            },
        ));
        let Some(checked) = checked else {
            // Cancelled, or on a drive that is away.
            let missing = self.answered.then(|| {
                let note = (!running).then(|| div().text_sm().text_color(muted).child("Not checked."));
                v_flex().gap_4().children(note).child(h_flex().child(again))
            });
            let page = page.children(missing);
            return v_flex().id("opened").size_full().child(back).child(div().flex_1().min_h_0().child(page));
        };

        let report = &checked.report;
        let (word, color) = verdict(report.score, cx);
        let mut page = page
            .child(
                h_flex()
                    .gap_3()
                    .items_end()
                    .text_color(color)
                    .child(display().text_3xl().child(marks(report.score)))
                    .child(div().text_lg().child(word)),
            )
            .child(v_flex().gap_1().children(report.findings.iter().map(|finding| div().child(finding.clone()))))
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("A likelihood, not proof: old, quiet or heavily filtered recordings can look cut off."),
            )
            .child(h_flex().child(again));
        if self.dev {
            let rows = facts(report).into_iter().map(|(name, value)| {
                h_flex().gap_3().text_sm().child(div().w_40().text_color(muted).child(name)).child(value)
            });
            page = page.child(v_flex().gap_1().children(rows));
            let note = |text: &'static str| div().text_sm().text_color(muted).child(text).into_any_element();
            page = page.child(match &self.picture {
                Some((drawn, Some((image, max_hz)))) if *drawn == id => v_flex()
                    .gap_1()
                    .text_xs()
                    .text_color(muted)
                    .child(format!("Spectrogram, 0 to {:.1} kHz", *max_hz as f32 / 1000.))
                    .child(
                        img(image.clone())
                            .w_full()
                            .h(px(220.))
                            .flex_none()
                            .object_fit(ObjectFit::Fill)
                            .border_1()
                            .border_color(cx.theme().border),
                    )
                    .into_any_element(),
                Some((drawn, None)) if *drawn == id => note("No spectrogram for this song."),
                _ => note("Drawing the spectrogram…"),
            });
        }
        v_flex().id("opened").size_full().child(back).child(div().flex_1().min_h_0().child(page))
    }
}

impl Focusable for QualityPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for QualityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.store.read(cx).library.clone();
        let tracks: HashMap<u64, &Track> = library.tracks.iter().map(|track| (track.id, track)).collect();
        let dev = Switch::new("dev-mode")
            .label("Dev mode")
            .checked(self.dev)
            .on_change(cx.listener(|this, on: &bool, _, cx| this.set_dev(*on, cx)));

        // A song that has left the library falls back to the list.
        let open = self.open.and_then(|id| {
            tracks.get(&id).filter(|t| t.quality_tag == QualityTag::Lossless).map(|t| (id, (*t).clone()))
        });
        // Nothing left for Esc to go back from.
        if open.is_none() {
            self.open = None;
        }
        let body = match open {
            Some((id, track)) => {
                let checked = self.results.iter().find(|checked| checked.track_id == id).cloned();
                self.detail(id, checked, track, cx).into_any_element()
            }
            None => {
                let rows = self
                    .results
                    .iter()
                    .filter_map(|checked| Some((checked.clone(), (*tracks.get(&checked.track_id)?).clone())))
                    .collect();
                self.list(rows, cx).into_any_element()
            }
        };

        v_flex()
            .size_full()
            .min_w_0()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Back, _, cx| {
                if this.open.is_some() {
                    this.show(None, cx);
                } else {
                    cx.propagate();
                }
            }))
            .child(header("Quality check").child(dev))
            .child(div().flex_1().min_h_0().child(motion::page(("quality", self.turn), body)))
    }
}
