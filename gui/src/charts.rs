//! YouTube's top songs on Discover, as covers: clicking one downloads it, or plays it if the
//! library already has it.

use std::ops::Range;

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::charts::{COUNTRIES, GENRES};
use omamusic_protocol::{Chart, ChartSong, Command};

use crate::grid;
use crate::settings;
use crate::store::{self, Changed, Store};
use crate::widgets::{AAC_NOTICE, content_width, empty, import_report, picture};

/// The country of a time zone, from the system's table of them.
fn country_of<'a>(table: &'a str, zone: &str) -> Option<&'a str> {
    table.lines().filter(|line| !line.starts_with('#')).find_map(|line| {
        let mut fields = line.split('\t');
        let (codes, _, name) = (fields.next()?, fields.next()?, fields.next()?);
        (name == zone).then(|| codes.split(',').next()).flatten()
    })
}

/// Where this computer seems to be: by its time zone, since many systems are set to US English
/// wherever they are, and by its language otherwise.
fn here() -> String {
    let zone = std::fs::read_link("/etc/localtime").ok();
    let zone = zone.as_ref().and_then(|path| path.to_str()?.split_once("zoneinfo/").map(|(_, zone)| zone));
    let table = std::fs::read_to_string("/usr/share/zoneinfo/zone1970.tab").unwrap_or_default();
    let language = std::env::var("LANG").ok();
    let region = language.as_deref().and_then(|lang| lang.split_once('_')?.1.get(..2));
    zone.and_then(|zone| country_of(&table, zone)).or(region).unwrap_or("us").to_lowercase()
}

/// The one of YouTube's countries with this code, or else the whole world.
fn country(code: &str) -> (&'static str, &'static str) {
    let (code, name, _) = COUNTRIES.iter().find(|(known, ..)| *known == code).unwrap_or(&COUNTRIES[0]);
    (code, name)
}

/// Whether naming the album would only say the title again, as with a single: "Song (feat. X)"
/// on "Song".
fn says_the_title_again(album: &str, title: &str) -> bool {
    let (album, title) = (album.to_lowercase(), title.to_lowercase());
    title.strip_prefix(&album).is_some_and(|rest| rest.is_empty() || rest.starts_with(" ("))
}

/// What a download of this song is called while it runs.
fn job_name(song: &ChartSong) -> String {
    format!("{} — {}", song.title, song.artist)
}

pub struct TopSongs {
    store: Entity<Store>,
    chart: Option<Chart>,
    /// Chosen among the genre charts, which only the United States has.
    genre: Option<&'static str>,
    country: &'static str,
    /// Counts requests, so that a slow answer does not replace a newer one.
    asked: u64,
    loading: bool,
    /// The last request failed; it is not repeated until something is chosen or reopened.
    failed: bool,
    downloading: bool,
    /// A download has finished since the chart was asked for.
    outdated: bool,
    beside: Pixels,
    size: Entity<grid::SizeControl>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl TopSongs {
    pub fn new(store: &Entity<Store>, beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, store, event, cx| {
                if matches!(event, Changed::Player) {
                    let running = store.read(cx).state.import.as_ref().is_some_and(|import| import.running);
                    // A finished download changes which songs are in the library. Asked about
                    // only when next looked at.
                    this.outdated |= this.downloading && !running;
                    this.downloading = running;
                    cx.notify();
                }
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        let saved = settings::text(settings::CHART_GENRE);
        let genre = GENRES.iter().find(|(name, _)| saved.as_deref() == Some(*name)).map(|(name, _)| *name);
        Self {
            store: store.clone(),
            chart: None,
            genre,
            country: country(&settings::text(settings::CHART_COUNTRY).unwrap_or_else(here)).0,
            asked: 0,
            loading: false,
            failed: false,
            downloading: false,
            outdated: false,
            beside,
            size: cx.new(grid::SizeControl::new),
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The genre in force.
    fn genre(&self) -> Option<&'static str> {
        self.genre.filter(|_| self.country == "us")
    }

    /// Asks for the chart again; the daemon fetches it only once it has grown old.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        self.outdated = false;
        self.loading = true;
        self.failed = false;
        let asked = self.asked;
        let command = Command::Chart { country: self.country.into(), genre: self.genre().map(String::from) };
        let reply = self.store.read(cx).ask(command, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                this.loading = false;
                let problem = match reply {
                    Ok(response) if response.ok => {
                        this.chart = response.chart;
                        None
                    }
                    Ok(response) => response.message,
                    Err(problem) => Some(problem),
                };
                if let Some(problem) = problem {
                    this.failed = true;
                    this.store.update(cx, |store, cx| store.report(problem, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.chart = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.load(cx);
    }

    fn set_genre(&mut self, genre: Option<&'static str>, cx: &mut Context<Self>) {
        settings::set_text(settings::CHART_GENRE, genre.unwrap_or_default());
        self.genre = genre;
        self.restart(cx);
    }

    fn set_country(&mut self, country: &'static str, cx: &mut Context<Self>) {
        settings::set_text(settings::CHART_COUNTRY, country);
        self.country = country;
        self.restart(cx);
    }

    fn open(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(song) = self.chart.as_ref().and_then(|chart| chart.songs.get(at)) else { return };
        let command = match song.track_id {
            Some(id) => Command::PlayTracks { ids: vec![id], start: 0 },
            None if self.downloading => {
                let problem = "Wait for the current download to finish, or cancel it.".to_string();
                return self.store.update(cx, |store, cx| store.report(problem, cx));
            }
            None => {
                Command::GetSong { title: song.title.clone(), artist: song.artist.clone(), video: song.video.clone() }
            }
        };
        store::send(&self.store, command, cx);
    }

    fn card(&self, at: usize, side: Pixels, job: Option<&str>, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let song = self.chart.as_ref()?.songs.get(at)?;
        let picture = picture(song.cover.as_ref(), side, false, cx);
        let line = if job == Some(job_name(song).as_str()) {
            "Downloading…".into()
        } else if song.track_id.is_some() {
            format!("In your library · {}", song.artist)
        } else {
            format!("{} · {}", at + 1, song.artist)
        };
        // A line of its own for the album, kept when there is none so that the rows stay even.
        let album = song.album.as_ref().filter(|album| !says_the_title_again(album, &song.title));
        let album = album.map_or_else(|| "\u{a0}".into(), String::clone);
        let muted = cx.theme().muted_foreground;
        let card = grid::card(("chart", at), picture, side, song.title.clone(), line, cx)
            .child(div().truncate().text_xs().text_color(muted).child(album));
        Some(card.on_click(cx.listener(move |this, _, _, cx| this.open(at, cx))))
    }

    fn tiles(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (columns, side) = grid::fit(content_width(window) - self.beside - px(32.), cx);
        let length = self.chart.as_ref().map_or(0, |chart| chart.songs.len());
        let draw = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
            let status = this.store.read(cx).state.import.clone();
            let job = status.as_ref().filter(|import| import.running).map(|import| import.name.as_str());
            range
                .map(|row| {
                    let first = row * columns;
                    let cards: Vec<_> =
                        (first..(first + columns).min(length)).filter_map(|at| this.card(at, side, job, cx)).collect();
                    h_flex().items_start().gap(grid::GAP).px_4().pb_4().children(cards)
                })
                .collect::<Vec<_>>()
        });
        uniform_list("chart", length.div_ceil(columns), draw).track_scroll(&self.scroll).size_full().into_any_element()
    }

    fn filters(&self, cx: &mut Context<Self>) -> Div {
        let (this, chosen) = (cx.entity(), self.genre);
        let genre =
            Button::new("genre").outline().label(chosen.unwrap_or("All genres")).dropdown_caret(true).dropdown_menu(
                move |mut menu, _, _| {
                    let names = GENRES.iter().map(|(name, _)| Some(*name));
                    for name in std::iter::once(None).chain(names) {
                        let this = this.clone();
                        menu = menu.item(
                            PopupMenuItem::new(name.unwrap_or("All genres"))
                                .checked(name == chosen)
                                .on_click(move |_, _, cx| this.update(cx, |this, cx| this.set_genre(name, cx))),
                        );
                    }
                    menu
                },
            );
        let (this, chosen) = (cx.entity(), self.country);
        let country_button = Button::new("country")
            .outline()
            .label(country(chosen).1)
            .dropdown_caret(true)
            .tooltip("Whose chart")
            .dropdown_menu(move |mut menu, _, _| {
                for (code, name, _) in &COUNTRIES {
                    let this = this.clone();
                    menu = menu.item(
                        PopupMenuItem::new(*name)
                            .checked(*code == chosen)
                            .on_click(move |_, _, cx| this.update(cx, |this, cx| this.set_country(code, cx))),
                    );
                }
                menu.scrollable(true).max_h(px(360.))
            });
        h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .py_2()
            .child(country_button)
            .children((self.country == "us").then_some(genre))
            .child(div().flex_1())
            .children(self.chart.is_some().then(|| self.size.clone()))
    }
}

impl Render for TopSongs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Nothing is fetched until this is looked at.
        if (self.chart.is_none() || self.outdated) && !self.loading && !self.failed {
            self.load(cx);
        }
        let muted = cx.theme().muted_foreground;
        let status = self.store.read(cx).state.import.clone();
        let what = match self.genre() {
            Some(_) => "This week's top music videos in this genre on YouTube",
            None => "This week's top songs on YouTube",
        };
        let saved = self.chart.as_ref().is_some_and(|chart| chart.stale);
        let about = if saved {
            format!("YouTube Music could not be reached: this is the chart saved earlier. {AAC_NOTICE}")
        } else if self.country == "us" {
            format!("{what}. Click a cover to download it. {AAC_NOTICE}")
        } else {
            format!("{what}. Click a cover to download it. Genres are listed for the United States. {AAC_NOTICE}")
        };
        let body = match &self.chart {
            Some(_) => self.tiles(window, cx),
            None if self.loading => empty("Loading the chart…", cx).into_any_element(),
            None => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(muted)
                .child("The chart could not be loaded.")
                .child(Button::new("retry-chart").outline().label("Try again").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.load(cx);
                    },
                )))
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .child(self.filters(cx))
            .child(div().flex_none().px_4().pb_2().text_xs().text_color(muted).child(about))
            .children(
                status.map(|status| div().flex_none().px_4().pb_2().child(import_report(&self.store, &status, cx))),
            )
            .child(div().flex_1().min_h_0().child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::{country_of, says_the_title_again};

    #[test]
    fn leaves_out_an_album_that_repeats_the_title() {
        assert!(says_the_title_again("LAST CHRISTMAS", "Last Christmas"));
        assert!(says_the_title_again("Kya Baat Hai", "Kya Baat Hai (feat. Pranjal)"));
        assert!(!says_the_title_again("Love", "Love Story"));
        assert!(!says_the_title_again("Merry Christmas", "All I Want for Christmas Is You"));
    }

    #[test]
    fn finds_the_country_of_a_time_zone() {
        let table = "# comment\nAE,OM,RE\t+2518+05518\tAsia/Dubai\tnote\nIN\t+2232+08822\tAsia/Kolkata\n";
        assert_eq!(country_of(table, "Asia/Kolkata"), Some("IN"));
        assert_eq!(country_of(table, "Asia/Dubai"), Some("AE"));
        assert_eq!(country_of(table, "Mars/Base"), None);
    }
}
