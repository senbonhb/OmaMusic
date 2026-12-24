//! Discover: top songs, mixes of the library and a YouTube search, or with the Soulseek switch
//! on, FLAC from Soulseek: a search and what is being downloaded.

use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, DiscoverStatus, Download, DownloadState, Folder, RemoteFile};

use crate::charts::TopSongs;
use crate::grid;
use crate::mixes::Mixes;
use crate::motion;
use crate::settings;
use crate::shell::{ARROWS, Back};
use crate::store::{self, Changed, Store};
use crate::theme;
use crate::widgets::{content_width, count, display, empty, format_time, header};
use crate::youtube::YoutubeSearch;

const ROW: Pixels = px(48.);
const TABS: [&str; 3] = ["Top songs", "Your mixes", "Search"];
const MIXES: usize = 1;

/// One line of the results: a folder, or a file in it.
#[derive(Clone, Copy)]
struct Line {
    folder: usize,
    file: Option<usize>,
}

pub struct DiscoverPage {
    store: Entity<Store>,
    query: Entity<InputState>,
    found: Vec<Folder>,
    /// The results revision asked for.
    rev: Option<u64>,
    grid: bool,
    /// In the grid, the folder being looked at.
    opened: Option<u64>,
    /// In the list, the folders showing their files.
    expanded: HashSet<u64>,
    scroll: UniformListScrollHandle,
    opened_scroll: UniformListScrollHandle,
    beside: Pixels,
    size: Entity<grid::SizeControl>,
    /// Which of the three parts shows while the Soulseek switch is off.
    tab: usize,
    charts: Entity<TopSongs>,
    mixes: Entity<Mixes>,
    youtube: Entity<YoutubeSearch>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

fn quality(file: &RemoteFile) -> String {
    let depth = file.bit_depth.map(|depth| format!("{depth}-bit"));
    let rate = file.sample_rate.map(|rate| format!("{} kHz", rate as f32 / 1000.));
    [depth, rate].into_iter().flatten().collect::<Vec<_>>().join(" / ")
}

/// A song's name without its track number and extension.
fn song_name(file: &str) -> &str {
    let name = file.strip_suffix(".flac").or_else(|| file.strip_suffix(".FLAC")).unwrap_or(file);
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = name.len() - rest.len();
    let rest = rest.trim_start();
    match rest.strip_prefix(['-', '.', '_', ')']) {
        Some(title) if (1..=3).contains(&digits) => title.trim_start(),
        _ => name,
    }
}

/// A folder with one match stands for that song.
fn title_of(folder: &Folder) -> String {
    match folder.files.as_slice() {
        [file] => song_name(&file.name).into(),
        _ => folder.name.clone(),
    }
}

fn about(folder: &Folder) -> String {
    let stated = folder.files.first().map(quality).filter(|text| !text.is_empty());
    let free = if folder.free { "free now" } else { "has a queue" };
    format!("{} · {} · {free}", stated.as_deref().unwrap_or("quality not stated"), folder.user)
}

/// The earliest id stays put while more files arrive.
fn key_of(folder: &Folder) -> u64 {
    folder.files.iter().map(|file| file.id).min().unwrap_or_default()
}

/// Drawn from the name, so that each tile is told apart at a glance.
fn tile(name: &str, side: Pixels, round: bool, cx: &App) -> AnyElement {
    let hue = name.chars().fold(7u32, |sum, c| (sum * 31 + c as u32) % 360);
    let initials: String = name
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    let shade = |hue: u32, saturation: f32, light: f32| hsla(hue as f32 / 360., saturation, light, 1.);
    div()
        .size(side)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(if round { side / 2. } else { cx.theme().radius })
        .bg(linear_gradient(
            135.,
            linear_color_stop(shade(hue, 0.55, 0.38), 0.),
            linear_color_stop(shade((hue + 50) % 360, 0.6, 0.18), 1.),
        ))
        .text_3xl()
        .font_family(theme::DISPLAY)
        .font_weight(FontWeight::BOLD)
        .child(initials)
        .into_any_element()
}

impl DiscoverPage {
    pub fn new(store: &Entity<Store>, beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Artist, album or song"));
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, _, event, cx| {
                if matches!(event, Changed::Player) {
                    this.follow(cx);
                }
            }),
            cx.subscribe(&query, |this: &mut Self, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.search(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        Self {
            store: store.clone(),
            query,
            found: Vec::new(),
            rev: None,
            grid: settings::is_set(settings::DISCOVER_GRID),
            opened: None,
            expanded: HashSet::new(),
            scroll: UniformListScrollHandle::new(),
            opened_scroll: UniformListScrollHandle::new(),
            beside,
            size: cx.new(grid::SizeControl::new),
            tab: settings::number(settings::DISCOVER_TAB).map_or(0, |at| at as usize).min(TABS.len() - 1),
            charts: cx.new(|cx| TopSongs::new(store, beside, window, cx)),
            mixes: cx.new(|cx| Mixes::new(store, beside, window, cx)),
            youtube: cx.new(|cx| YoutubeSearch::new(store, window, cx)),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Brings what is showing up to date; called when the page is opened.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.store.read(cx).state.discover.is_some() {
            return;
        }
        match self.tab {
            0 => self.charts.update(cx, |charts, cx| charts.load(cx)),
            MIXES => self.mixes.update(cx, |mixes, cx| mixes.load(cx)),
            _ => {}
        }
    }

    fn set_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        settings::set_number(settings::DISCOVER_TAB, tab as f32);
        self.tab = tab;
        self.refresh(cx);
        cx.notify();
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let rev = self.store.read(cx).state.discover.as_ref().map(|discover| discover.results_rev);
        if rev.is_none() {
            self.found.clear();
            self.opened = None;
        }
        if self.rev != rev {
            self.rev = rev;
            if rev.is_some() {
                self.load(rev, cx);
            }
        }
        cx.notify();
    }

    fn load(&mut self, rev: Option<u64>, cx: &mut Context<Self>) {
        let reply = self.store.read(cx).ask(Command::DiscoverResults, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                // Unless newer results have been asked for meanwhile.
                if this.rev == rev
                    && let Ok(response) = reply
                {
                    this.found = response.found.unwrap_or_default();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().trim().to_string();
        let ready = self.store.read(cx).state.discover.as_ref().is_some_and(|discover| discover.ready);
        if ready && !query.is_empty() {
            self.opened = None;
            self.expanded.clear();
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
            store::send(&self.store, Command::DiscoverSearch { query }, cx);
        }
    }

    fn set_grid(&mut self, grid: bool, cx: &mut Context<Self>) {
        settings::set(settings::DISCOVER_GRID, grid);
        self.grid = grid;
        self.opened = None;
        cx.notify();
    }

    fn download_button(&self, id: impl Into<ElementId>, files: &[RemoteFile]) -> Button {
        let store = self.store.clone();
        let ids: Vec<u64> = files.iter().map(|file| file.id).collect();
        Button::new(id).small().on_click(move |_, _, cx| {
            // Not also opening or closing the folder.
            cx.stop_propagation();
            store::send(&store, Command::DiscoverDownload { ids: ids.clone() }, cx);
        })
    }

    fn line(&self, line: Line, cx: &mut Context<Self>) -> AnyElement {
        let Some(folder) = self.found.get(line.folder) else { return div().into_any_element() };
        let muted = cx.theme().muted_foreground;
        let row = h_flex().h(ROW).w_full().gap_3().px_4().border_b_1().border_color(cx.theme().border);
        match line.file.and_then(|file| folder.files.get(file)) {
            Some(file) => row
                .pl_10()
                .text_sm()
                .child(div().flex_1().min_w_0().truncate().child(file.name.clone()))
                .child(div().flex_none().text_color(muted).child(quality(file)))
                .child(
                    div()
                        .flex_none()
                        .text_color(muted)
                        .children(file.seconds.map(|seconds| format_time(Some(u64::from(seconds) * 1000)))),
                )
                .child(div().flex_none().text_color(muted).child(size(file.size)))
                .child(
                    self.download_button(("download", file.id), std::slice::from_ref(file))
                        .ghost()
                        .icon(IconName::Download)
                        .tooltip("Download"),
                )
                .into_any_element(),
            None => {
                let key = key_of(folder);
                let open = self.expanded.contains(&key);
                let total = folder.files.iter().map(|file| file.size).sum();
                let line = format!("{} FLAC · {} · {}", folder.files.len(), size(total), about(folder));
                let focused = cx.theme().muted;
                row.id(("folder", key))
                    .tab_index(0)
                    .cursor_pointer()
                    .focus_visible(move |style| style.bg(focused))
                    .child(Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_sm().child(folder.name.clone()))
                            .child(div().truncate().text_xs().text_color(muted).child(line)),
                    )
                    .child(self.download_button(("download-all", key), &folder.files).outline().label("Download all"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded.remove(&key) {
                            this.expanded.insert(key);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            }
        }
    }

    /// Folders and files as rows of one height, so that only those in sight are drawn.
    fn rows(&self, lines: Vec<Line>, scroll: &UniformListScrollHandle, cx: &mut Context<Self>) -> AnyElement {
        let length = lines.len();
        let draw = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
            range.filter_map(|at| lines.get(at)).map(|&line| this.line(line, cx)).collect::<Vec<_>>()
        });
        uniform_list("results", length, draw).track_scroll(scroll).size_full().into_any_element()
    }

    fn tiles(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (columns, side) = grid::fit(content_width(window) - self.beside - px(32.), cx);
        let rows = self.found.len().div_ceil(columns);
        let draw = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
            range
                .map(|row| {
                    let first = row * columns;
                    let cards: Vec<_> = (first..(first + columns).min(this.found.len()))
                        .map(|at| {
                            let folder = &this.found[at];
                            let (key, title) = (key_of(folder), title_of(folder));
                            let line = format!("{} · {}", count(folder.files.len(), "song"), folder.user);
                            let picture = tile(&title, side, folder.files.len() == 1, cx);
                            grid::card(("tile", key), picture, side, title, line, cx).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.opened = Some(key);
                                    // Its own scroll, so the grid keeps its place.
                                    this.opened_scroll.scroll_to_item(0, ScrollStrategy::Top);
                                    cx.notify();
                                },
                            ))
                        })
                        .collect();
                    h_flex().items_start().gap(grid::GAP).px_4().pb_4().children(cards)
                })
                .collect::<Vec<_>>()
        });
        uniform_list("tiles", rows, draw).track_scroll(&self.scroll).size_full().into_any_element()
    }

    fn results(&self, status: &DiscoverStatus, window: &Window, cx: &mut Context<Self>) -> Div {
        let column = v_flex().flex_1().min_h_0();
        if self.found.is_empty() {
            let none = status.ready && !status.searching && status.results_rev > 0;
            return column.children(none.then(|| empty("No FLAC found. Try fewer words.", cx)));
        }
        let opened = self
            .opened
            .filter(|_| self.grid)
            .and_then(|key| self.found.iter().position(|folder| key_of(folder) == key));
        let views = TabBar::new("views")
            .segmented()
            .selected_index(usize::from(self.grid))
            .on_click(cx.listener(|this, at: &usize, _, cx| this.set_grid(*at == 1, cx)))
            .children(["List", "Grid"].map(|label| Tab::new().label(label)));
        let back = opened.map(|_| {
            Button::new("all-results").ghost().icon(IconName::ArrowLeft).label("All results").on_click(cx.listener(
                |this, _, _, cx| {
                    this.opened = None;
                    cx.notify();
                },
            ))
        });
        let bar = h_flex().flex_none().justify_between().px_4().py_2().child(div().children(back)).child(
            h_flex()
                .gap_3()
                .children((self.grid && opened.is_none()).then(|| self.size.clone()))
                .child(div().key_context(ARROWS).child(views)),
        );

        let body = match opened {
            Some(at) => {
                let folder = &self.found[at];
                let label = if folder.files.len() == 1 { "Download" } else { "Download all" };
                let title =
                    h_flex()
                        .flex_none()
                        .justify_between()
                        .gap_3()
                        .px_4()
                        .pb_2()
                        .child(v_flex().min_w_0().child(display().truncate().text_2xl().child(title_of(folder))).child(
                            div().truncate().text_sm().text_color(cx.theme().muted_foreground).child(about(folder)),
                        ))
                        .child(
                            self.download_button("download-opened", &folder.files)
                                .primary()
                                .icon(IconName::Download)
                                .label(label),
                        );
                let lines = (0..folder.files.len()).map(|file| Line { folder: at, file: Some(file) }).collect();
                v_flex().size_full().child(title).child(div().flex_1().min_h_0().child(self.rows(
                    lines,
                    &self.opened_scroll,
                    cx,
                )))
            }
            None if self.grid => v_flex().size_full().child(div().size_full().child(self.tiles(window, cx))),
            None => {
                let mut lines = Vec::new();
                for (at, folder) in self.found.iter().enumerate() {
                    lines.push(Line { folder: at, file: None });
                    if self.expanded.contains(&key_of(folder)) {
                        lines.extend((0..folder.files.len()).map(|file| Line { folder: at, file: Some(file) }));
                    }
                }
                v_flex().size_full().child(div().size_full().child(self.rows(lines, &self.scroll, cx)))
            }
        };
        // Opening a folder, and coming back, each rise into place.
        // Named by the folder, not its place: results are re-sorted as they arrive.
        let body = motion::page(("found", opened.and(self.opened).unwrap_or(0)), body);
        column.child(bar).child(div().flex_1().min_h_0().child(body))
    }

    fn downloads(&self, downloads: &[Download], cx: &App) -> Option<Stateful<Div>> {
        let muted = cx.theme().muted_foreground;
        let rows = downloads.iter().map(|download| {
            let &Download { id, done, size: total, state, .. } = download;
            let running = matches!(state, DownloadState::Queued | DownloadState::Downloading);
            let percent = if total > 0 { done as f32 / total as f32 * 100. } else { 0. };
            let text = match state {
                DownloadState::Done => "In your library".into(),
                DownloadState::Failed => download.note.clone().unwrap_or_else(|| "Failed".into()),
                DownloadState::Queued => "Waiting".into(),
                DownloadState::Downloading => format!("{}%", percent as u32),
            };
            let store = self.store.clone();
            h_flex()
                .flex_none()
                .gap_3()
                .text_sm()
                .child(div().flex_1().min_w_0().truncate().child(download.name.clone()))
                .children((state == DownloadState::Downloading).then(|| {
                    div().w_32().child(
                        Progress::new(("progress", id)).value(percent).accessibility_label(download.name.clone()),
                    )
                }))
                .child(div().flex_none().text_color(muted).child(text))
                .child(
                    Button::new(("clear", id))
                        .ghost()
                        .small()
                        .icon(IconName::X)
                        .tooltip(if running { "Cancel" } else { "Clear" })
                        .on_click(move |_, _, cx| store::send(&store, Command::DiscoverCancel { id }, cx)),
                )
        });
        (!downloads.is_empty()).then(|| {
            v_flex().id("downloads").flex_none().max_h(px(160.)).overflow_y_scroll().px_4().py_2().children(rows)
        })
    }
}

/// Whether the Soulseek switch is off.
fn status_off(page: &DiscoverPage, cx: &App) -> bool {
    page.store.read(cx).state.discover.is_none()
}

impl Focusable for DiscoverPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiscoverPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.store.read(cx).state.discover.clone();
        let muted = cx.theme().muted_foreground;
        let store = self.store.clone();

        let switch = v_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pb_2()
            .child(
                Switch::new("soulseek")
                    .label("Soulseek FLAC downloads")
                    .checked(status.is_some())
                    .on_change(move |&enabled, _, cx| store::send(&store, Command::Discover { enabled }, cx)),
            )
            .child(div().text_xs().text_color(muted).child(
                "Soulseek is peer to peer: other users see your IP address and can download what you share. \
                 Results do not say what is free to copy, so check a release’s licence before you download or share it.",
            ));

        let page =
            v_flex().size_full().min_w_0().track_focus(&self.focus).on_action(cx.listener(|this, _: &Back, _, cx| {
                let mix = status_off(this, cx) && this.tab == MIXES && this.mixes.update(cx, |m, cx| m.close(cx));
                if this.opened.take().is_some() || mix {
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }));
        let tabs = status.is_none().then(|| {
            let tabs = TabBar::new("parts")
                .segmented()
                .selected_index(self.tab)
                .on_click(cx.listener(|this, at: &usize, _, cx| this.set_tab(*at, cx)))
                .children(TABS.map(|label| Tab::new().label(label)));
            div().key_context(ARROWS).child(tabs)
        });
        let page = page.child(header("Discover").children(tabs)).child(switch);
        let Some(status) = status else {
            let body = match self.tab {
                0 => self.charts.clone().into_any_element(),
                MIXES => self.mixes.clone().into_any_element(),
                _ => self.youtube.clone().into_any_element(),
            };
            return page.child(div().flex_1().min_h_0().child(body));
        };

        let signed_in = match &status.error {
            Some(error) => error.clone(),
            None if status.ready => format!(
                "Signed in as {}. Sharing {} from {}",
                status.username,
                count(status.shared_files as usize, "file"),
                status.shared_folder
            ),
            None => "Connecting…".into(),
        };
        let unready = !status.ready || self.query.read(cx).value().trim().is_empty();
        let search = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .py_2()
            .child(div().flex_1().max_w(px(480.)).child(Input::new(&self.query)))
            .child(
                Button::new("search")
                    .primary()
                    .icon(IconName::Search)
                    .label("Search")
                    .disabled(unready)
                    .on_click(cx.listener(|this, _, _, cx| this.search(cx))),
            )
            .children(status.searching.then(|| div().text_sm().text_color(muted).child("Searching…")));

        page.child(div().flex_none().px_4().text_xs().text_color(muted).child(signed_in))
            .child(search)
            .children(self.downloads(&status.downloads, cx))
            .child(self.results(&status, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::song_name;

    #[test]
    fn drops_the_track_number_and_extension() {
        assert_eq!(song_name("01 - Loser.flac"), "Loser");
        assert_eq!(song_name("3. Loser.FLAC"), "Loser");
        assert_eq!(song_name("1999.flac"), "1999");
        assert_eq!(song_name("7 Rings.flac"), "7 Rings");
    }
}
