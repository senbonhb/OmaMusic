//! Playlists made from what is already in the library, each with its own look. They need no
//! network, and are reshuffled once a day.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, Played, Track};

use crate::grid;
use crate::motion;
use crate::store::{Changed, Store};
use crate::track_list::{Rows, TrackList};
use crate::widgets::{content_width, count, display, empty, play_buttons, summary};

/// Songs in a mix, at most, and fewer than `FEWEST` make none.
const MOST: usize = 50;
const FEWEST: usize = 5;
/// How many genres get a mix of their own.
const GENRES: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct Mix {
    name: String,
    about: &'static str,
    /// The colour of its tile, in degrees round the wheel, and its picture.
    hue: u16,
    icon: IconName,
    ids: Vec<u64>,
}

/// The mixes a library and its history allow. `day` settles the order until tomorrow.
fn build(tracks: &[Track], recent: &[Played], ever: &[Played], day: u64) -> Vec<Mix> {
    // A video with no sound has no place in a mix.
    let tracks: Vec<&Track> = tracks.iter().filter(|track| track.codec != "no audio").collect();
    let mut mixes = Vec::new();
    let mut add = |name: String, about: &'static str, hue: u16, icon: IconName, mut ids: Vec<u64>| {
        if ids.len() < FEWEST {
            return;
        }
        let mut hasher = DefaultHasher::new();
        (&name, day).hash(&mut hasher);
        fastrand::Rng::with_seed(hasher.finish()).shuffle(&mut ids);
        ids.truncate(MOST);
        mixes.push(Mix { name, about, hue, icon, ids });
    };
    let ids = |keep: &dyn Fn(&Track) -> bool| -> Vec<u64> {
        tracks.iter().filter(|track| keep(track)).map(|track| track.id).collect()
    };

    let by_path: HashMap<&str, u64> = tracks.iter().map(|track| (track.path.as_str(), track.id)).collect();
    // Already most played first, so the cut keeps the right ones.
    let repeated = recent.iter().filter_map(|song| by_path.get(song.path.as_str()).copied()).take(MOST).collect();
    add("On repeat".into(), "What you have played most this month.", 12, IconName::Repeat, repeated);

    add("Favourites".into(), "Songs you gave four or five stars.", 45, IconName::Star, ids(&|t| t.rating >= Some(4)));

    // Before anything has been played, every song would be "not played yet".
    if !ever.is_empty() {
        let heard: HashSet<&str> = ever.iter().map(|song| song.path.as_str()).collect();
        let unheard = ids(&|t| !heard.contains(t.path.as_str()));
        add("Not played yet".into(), "Songs you have not got to.", 165, IconName::Compass, unheard);
    }

    let mut newest = ids(&|_| true);
    newest.sort_unstable_by(|a, b| b.cmp(a));
    newest.truncate(MOST);
    add("New arrivals".into(), "The latest additions to your library.", 205, IconName::Plus, newest);

    let mut genres: HashMap<&str, usize> = HashMap::new();
    for track in &tracks {
        if let Some(genre) = track.genre.as_deref() {
            *genres.entry(genre).or_default() += 1;
        }
    }
    let mut genres: Vec<(&str, usize)> = genres.into_iter().collect();
    genres.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (at, (genre, _)) in genres.into_iter().take(GENRES).enumerate() {
        let songs = ids(&|t| t.genre.as_deref() == Some(genre));
        add(format!("{genre} mix"), "From one of your main genres.", 270 + 25 * at as u16, IconName::Music, songs);
    }

    let mut decades: Vec<u32> = tracks.iter().filter_map(|t| t.year).filter(|&y| y >= 1950).map(|y| y / 10).collect();
    decades.sort_unstable();
    decades.dedup();
    for decade in decades {
        let songs = ids(&|t| t.year.is_some_and(|year| year / 10 == decade));
        let short = if decade < 200 { (decade % 10) * 10 } else { decade * 10 };
        let hue = ((decade - 190) * 47 % 360) as u16;
        add(format!("The {short}s"), "Songs from that decade.", hue, IconName::DiscAlbum, songs);
    }
    mixes
}

/// The square that gives a mix its look.
fn tile(mix: &Mix, side: Pixels, cx: &App) -> AnyElement {
    let shade = |hue: u16, light: f32| hsla(f32::from(hue % 360) / 360., 0.6, light, 1.);
    h_flex()
        .size(side)
        .flex_none()
        .justify_center()
        .rounded(cx.theme().radius)
        .bg(linear_gradient(
            135.,
            linear_color_stop(shade(mix.hue, 0.40), 0.),
            linear_color_stop(shade(mix.hue + 50, 0.16), 1.),
        ))
        // The tile is dark under every theme.
        .text_color(white())
        .child(Icon::new(mix.icon).size(side / 3.))
        .into_any_element()
}

pub struct Mixes {
    store: Entity<Store>,
    recent: Vec<Played>,
    ever: Vec<Played>,
    mixes: Vec<Mix>,
    /// The history has been read.
    answered: bool,
    asked: u64,
    /// The mix being looked at, by name.
    open: Option<String>,
    beside: Pixels,
    list: Entity<TrackList>,
    size: Entity<grid::SizeControl>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl Mixes {
    pub fn new(store: &Entity<Store>, beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, _, event, cx| {
                if matches!(event, Changed::Library) {
                    this.rebuild(false, cx);
                }
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        Self {
            store: store.clone(),
            recent: Vec::new(),
            ever: Vec::new(),
            mixes: Vec::new(),
            answered: false,
            asked: 0,
            open: None,
            beside,
            list: cx.new(|cx| TrackList::new(store, beside, window, cx)),
            size: cx.new(grid::SizeControl::new),
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Reads the history and makes the mixes from it.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let asked = self.asked;
        let store = self.store.read(cx);
        let recent = store.ask(Command::Listening { days: Some(30) }, cx);
        let ever = store.ask(Command::Listening { days: None }, cx);
        cx.spawn(async move |this, cx| {
            let replies = (recent.await, ever.await);
            let _ = this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                let mut problem = None;
                // What could not be read again stays as it was.
                for (reply, history) in [(replies.0, &mut this.recent), (replies.1, &mut this.ever)] {
                    match reply {
                        Ok(response) if response.ok => *history = response.listening.unwrap_or_default(),
                        Ok(response) => problem = response.message,
                        Err(e) => problem = Some(e),
                    }
                }
                if let Some(problem) = problem {
                    this.store.update(cx, |store, cx| store.report(problem, cx));
                }
                this.answered = true;
                this.rebuild(false, cx);
            });
        })
        .detach();
    }

    fn rebuild(&mut self, restart: bool, cx: &mut Context<Self>) {
        if !self.answered {
            return;
        }
        let library = self.store.read(cx).library.clone();
        let day = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() / 86_400);
        self.mixes = build(&library.tracks, &self.recent, &self.ever, day);
        let Some(mix) = self.open.as_ref().and_then(|name| self.mixes.iter().find(|mix| &mix.name == name)) else {
            self.open = None;
            return cx.notify();
        };
        let by_id: HashMap<u64, &Track> = library.tracks.iter().map(|track| (track.id, track)).collect();
        let songs: Vec<Track> = mix.ids.iter().filter_map(|id| by_id.get(id).map(|&track| track.clone())).collect();
        self.list.update(cx, |list, cx| list.set(songs, Rows::Songs, "This mix is empty.", restart, cx));
        cx.notify();
    }

    fn show(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open = Some(name);
        self.rebuild(true, cx);
        // So the arrows and Enter reach its songs.
        self.list.focus_handle(cx).focus(window, cx);
    }

    /// Goes back to the tiles; `false` if they were showing already.
    pub fn close(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.open.take().is_some()
    }

    fn tiles(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (columns, side) = grid::fit(content_width(window) - self.beside - px(32.), cx);
        let rows = self.mixes.len().div_ceil(columns);
        let draw = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
            range
                .map(|row| {
                    let cards: Vec<_> = this
                        .mixes
                        .iter()
                        .enumerate()
                        .skip(row * columns)
                        .take(columns)
                        .map(|(at, mix)| {
                            let (picture, name) = (tile(mix, side, cx), mix.name.clone());
                            let songs = count(mix.ids.len(), "song");
                            grid::card(("mix", at), picture, side, name.clone(), songs, cx)
                                .on_click(cx.listener(move |this, _, window, cx| this.show(name.clone(), window, cx)))
                        })
                        .collect();
                    h_flex().items_start().gap(grid::GAP).px_4().pb_4().children(cards)
                })
                .collect::<Vec<_>>()
        });
        uniform_list("mixes", rows, draw).track_scroll(&self.scroll).size_full().into_any_element()
    }
}

impl Render for Mixes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Shown without having been opened: the Soulseek switch has just gone off.
        if self.asked == 0 {
            self.load(cx);
        }
        let muted = cx.theme().muted_foreground;
        let open = self.open.as_ref().and_then(|name| self.mixes.iter().find(|mix| &mix.name == name));
        let turn = open.map_or_else(String::new, |mix| mix.name.clone());
        let body = if let Some(mix) = open {
            let back = h_flex().flex_none().px_4().pb_2().child(
                Button::new("all-mixes")
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .label("All mixes")
                    .tooltip("Back (Esc)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close(cx);
                    })),
            );
            let title = h_flex()
                .flex_none()
                .gap_2()
                .px_4()
                .pb_3()
                .child(
                    v_flex().flex_1().min_w_0().child(display().truncate().text_2xl().child(mix.name.clone())).child(
                        div().truncate().text_sm().text_color(muted).child(format!(
                            "{} {}.",
                            mix.about,
                            summary(self.list.read(cx).tracks(cx))
                        )),
                    ),
                )
                .children(play_buttons(&self.store, &self.list, cx));
            v_flex().size_full().child(back).child(title).child(div().flex_1().min_h_0().child(self.list.clone()))
        } else if self.mixes.is_empty() {
            let text = if self.store.read(cx).library.tracks.is_empty() {
                "No music yet. Add a folder under Folders."
            } else {
                "Mixes appear once your library has a few songs."
            };
            div().size_full().children(self.answered.then(|| empty(text, cx)))
        } else {
            let bar = h_flex().flex_none().justify_end().px_4().py_2().child(self.size.clone());
            v_flex().size_full().child(bar).child(div().flex_1().min_h_0().child(self.tiles(window, cx)))
        };
        let id = ElementId::Name(format!("mix-{turn}").into());
        div().size_full().child(motion::page(id, body))
    }
}

#[cfg(test)]
mod tests {
    use super::{Track, build};
    use omamusic_protocol::{Played, QualityTag};

    fn track(id: u64, year: u32, genre: &str, rating: Option<u8>) -> Track {
        Track {
            id,
            path: format!("/{id}"),
            title: String::new(),
            artist: None,
            album: None,
            album_artist: None,
            track_no: None,
            disc_no: None,
            year: Some(year),
            duration_ms: None,
            sample_rate: 44_100,
            bit_depth: Some(16),
            codec: "flac".into(),
            quality_tag: QualityTag::Lossless,
            has_video: false,
            art_path: None,
            video_url: None,
            genre: Some(genre.into()),
            rating,
        }
    }

    #[test]
    fn makes_mixes_only_where_there_is_enough() {
        let tracks: Vec<Track> =
            (1..=12).map(|id| track(id, if id <= 6 { 1994 } else { 2003 }, "Rock", (id <= 2).then_some(5))).collect();
        let played = |id: u64| Played { path: format!("/{id}"), title: String::new(), artist: None, plays: 1 };
        let ever: Vec<Played> = (1..=4).map(played).collect();
        let mixes = build(&tracks, &ever, &ever, 1);
        let names: Vec<&str> = mixes.iter().map(|mix| mix.name.as_str()).collect();
        // Four played songs are too few to be "on repeat", and two stars too few for favourites.
        assert_eq!(names, ["Not played yet", "New arrivals", "Rock mix", "The 90s", "The 2000s"]);
        assert_eq!(mixes[0].ids.len(), 8);
        assert_eq!(build(&tracks, &ever, &ever, 1), mixes);
        assert_ne!(build(&tracks, &ever, &ever, 2)[1].ids, mixes[1].ids);
    }
}
