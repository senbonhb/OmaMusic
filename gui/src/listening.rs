//! Your listening: the artists and songs played most, from the history kept on this computer.

use std::collections::HashMap;

use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, Played, Track};

use crate::grid;
use crate::settings;
use crate::shell::ARROWS;
use crate::songs::primary_artist;
use crate::store::{self, Changed, Store};
use crate::track_list::{Rows, TrackList};
use crate::widgets::{content_width, count, cover, display, empty, header, play_buttons};

/// Each choice and how many days back it reaches.
const PERIODS: [(&str, Option<u32>); 3] = [("Week", Some(7)), ("Month", Some(30)), ("All time", None)];
/// The longest list of songs shown.
const SONGS: usize = 50;
/// The artists' pictures. Small, to leave the songs most of the page.
const ARTIST: Pixels = px(112.);

pub struct ListeningPage {
    store: Entity<Store>,
    period: usize,
    /// Most played first.
    played: Vec<Played>,
    /// The history has been read for the chosen period.
    answered: bool,
    /// The song last seen playing: a change may mean a new entry in the history.
    playing: Option<String>,
    list: Entity<TrackList>,
    beside: Pixels,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// Plays summed by first-named artist, the most played first.
fn top_artists(played: &[Played]) -> Vec<(String, u32)> {
    let mut artists: Vec<(String, u32)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for song in played {
        let Some(name) = song.artist.as_deref() else { continue };
        let name = primary_artist(name);
        let at = *places.entry(name.to_lowercase()).or_insert_with(|| {
            artists.push((name.to_string(), 0));
            artists.len() - 1
        });
        artists[at].1 += song.plays;
    }
    artists.sort_by_key(|(_, plays)| std::cmp::Reverse(*plays));
    artists
}

fn by(track: &Track, artist: &str) -> bool {
    track.artist.as_deref().is_some_and(|name| primary_artist(name).eq_ignore_ascii_case(artist))
}

impl ListeningPage {
    pub fn new(store: &Entity<Store>, beside: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| TrackList::new(store, beside, window, cx));
        let subscriptions = vec![
            cx.subscribe(store, |this: &mut Self, store, event, cx| {
                let playing = store.read(cx).state.track.as_ref().map(|track| track.path.clone());
                match event {
                    Changed::Player if this.playing != playing => {
                        this.playing = playing;
                        this.load(cx);
                    }
                    Changed::Library => this.show(false, cx),
                    _ => {}
                }
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        let period = settings::number(settings::LISTENING_PERIOD).map_or(0, |at| at as usize);
        Self {
            store: store.clone(),
            period: period.min(PERIODS.len() - 1),
            played: Vec::new(),
            answered: false,
            playing: None,
            list,
            beside,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Reads the history again.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let period = self.period;
        let reply = self.store.read(cx).ask(Command::Listening { days: PERIODS[period].1 }, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                // Unless another period has been chosen meanwhile.
                if this.period != period {
                    return;
                }
                let problem = match reply {
                    Ok(response) if response.ok => {
                        this.played = response.listening.unwrap_or_default();
                        this.answered = true;
                        this.show(false, cx);
                        None
                    }
                    Ok(response) => response.message,
                    Err(problem) => Some(problem),
                };
                if let Some(problem) = problem {
                    this.store.update(cx, |store, cx| store.report(problem, cx));
                }
            });
        })
        .detach();
    }

    fn choose(&mut self, period: usize, cx: &mut Context<Self>) {
        settings::set_number(settings::LISTENING_PERIOD, period as f32);
        self.period = period;
        self.played.clear();
        self.answered = false;
        self.show(true, cx);
        self.load(cx);
    }

    /// Fills the list with the most played songs that are still in the library.
    fn show(&mut self, restart: bool, cx: &mut Context<Self>) {
        let library = self.store.read(cx).library.clone();
        let by_path: HashMap<&str, &Track> = library.tracks.iter().map(|track| (track.path.as_str(), track)).collect();
        let (songs, plays): (Vec<Track>, Vec<u32>) = self
            .played
            .iter()
            .filter_map(|song| Some(((*by_path.get(song.path.as_str())?).clone(), song.plays)))
            .take(SONGS)
            .unzip();
        let none = "These songs are no longer in your library.";
        self.list.update(cx, |list, cx| list.set(songs, Rows::Played(plays), none, restart, cx));
        cx.notify();
    }

    /// One row of the most played artists; clicking one plays their songs listed below.
    fn artists(&self, tracks: &[Track], window: &Window, cx: &App) -> Option<Div> {
        let artists = top_artists(&self.played);
        if artists.is_empty() {
            return None;
        }
        let width = content_width(window) - self.beside - px(32.);
        let fit = ((width + grid::GAP) / (ARTIST + grid::GAP)).max(1.) as usize;
        let cards = artists.into_iter().take(fit).enumerate().map(|(at, (name, plays))| {
            let art = tracks.iter().find(|track| track.art_path.is_some() && by(track, &name));
            let picture = cover(art, ARTIST, true, cx);
            let ids: Vec<u64> =
                self.list.read(cx).tracks(cx).iter().filter(|track| by(track, &name)).map(|track| track.id).collect();
            let store = self.store.clone();
            let line = count(plays as usize, "play");
            grid::card(("top-artist", at), picture, ARTIST, name, line, cx).on_click(move |_, _, cx| {
                if !ids.is_empty() {
                    store::send(&store, Command::PlayTracks { ids: ids.clone(), start: 0 }, cx);
                }
            })
        });
        Some(h_flex().flex_none().items_start().gap(grid::GAP).px_4().pb_4().children(cards))
    }
}

impl Focusable for ListeningPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ListeningPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let library = self.store.read(cx).library.clone();
        let periods = TabBar::new("periods")
            .segmented()
            .selected_index(self.period)
            .on_click(cx.listener(|this, at: &usize, _, cx| this.choose(*at, cx)))
            .children(PERIODS.map(|(label, _)| Tab::new().label(label)));

        let page = v_flex()
            .size_full()
            .min_w_0()
            .track_focus(&self.focus)
            .child(header("Your listening").child(div().key_context(ARROWS).child(periods)));
        if self.played.is_empty() {
            let text = if self.period == 2 {
                "Nothing yet. A song counts once you have heard half of it."
            } else {
                "Nothing played in this time."
            };
            return page.child(div().flex_1().children(self.answered.then(|| empty(text, cx))));
        }
        let songs = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pb_3()
            .child(display().text_lg().child("Top songs"))
            .child(div().flex_1())
            .children(play_buttons(&self.store, &self.list, cx));
        page.children(self.artists(&library.tracks, window, cx))
            .child(songs)
            .child(div().flex_1().min_h_0().child(self.list.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Played, top_artists};

    #[test]
    fn plays_add_up_under_the_first_named_artist() {
        let song = |artist: Option<&str>, plays| Played {
            path: String::new(),
            title: String::new(),
            artist: artist.map(String::from),
            plays,
        };
        let played = [song(Some("Solo"), 3), song(Some("Band"), 2), song(Some("band, Guest"), 2), song(None, 9)];
        assert_eq!(top_artists(&played), [("Band".to_string(), 4), ("Solo".to_string(), 3)]);
    }
}
