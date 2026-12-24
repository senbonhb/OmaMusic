//! YouTube's weekly charts, for Discover, as YouTube Music names them: the songs, their albums
//! and covers, and which of them are already in the library. Nothing about the listener is sent
//! beyond the country whose chart is asked for.

use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use omamusic_protocol::charts::{COUNTRIES, GENRES};
use omamusic_protocol::{Chart, ChartSong, Track};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::import;
use crate::library::Library;
use crate::paths::{Kind, app_dir, hide_console};

/// A saved chart this young is not fetched again, in seconds.
const FRESH: u64 = 6 * 3600;
/// What YouTube Music's own site calls itself when it asks.
const CLIENT: (&str, &str) = ("WEB_REMIX", "1.20261201.01.00");
/// Narrows a search to songs, as opposed to videos, albums and the rest.
const SONGS_ONLY: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D";
/// Songs looked up at once.
const AT_ONCE: usize = 8;

#[derive(Serialize, Deserialize)]
struct Saved {
    fetched_at: u64,
    songs: Vec<Listed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Listed {
    /// The video the chart ranks.
    ranked: String,
    /// What a download takes: the song on its album where one was found, else `ranked`.
    video: String,
    title: String,
    artist: String,
    album: Option<String>,
    cover: Option<String>,
}

/// The top songs in `country`, or of one `genre` in the United States.
pub fn chart(library: &Library, country: &str, genre: Option<&str>) -> Result<Chart> {
    let (key, playlist) = match genre {
        Some(genre) => GENRES
            .iter()
            .position(|(name, _)| *name == genre)
            .map(|at| (format!("us-{at}"), GENRES[at].1))
            .ok_or_else(|| anyhow!("YouTube has no chart for that genre"))?,
        None => COUNTRIES
            .iter()
            .find(|(code, ..)| *code == country)
            .map(|(code, _, playlist)| ((*code).to_string(), *playlist))
            .ok_or_else(|| anyhow!("YouTube has no chart for that country"))?,
    };
    let folder = app_dir(Kind::Cache)?.join("charts");
    let covers = folder.join("covers");
    std::fs::create_dir_all(&covers)?;
    let file = folder.join(format!("youtube-{key}.json"));
    let saved: Option<Saved> = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    // A genre chart is the United States' whatever country is chosen.
    let region = if genre.is_some() { "us" } else { country };

    let (saved, stale) = match saved {
        Some(saved) if now.saturating_sub(saved.fetched_at) < FRESH => (saved, false),
        saved => match fetch(playlist, region, saved.as_ref().map_or(&[], |saved| &saved.songs)) {
            Ok(songs) => {
                let fresh = Saved { fetched_at: now, songs };
                std::fs::write(&file, serde_json::to_vec(&fresh)?)?;
                (fresh, false)
            }
            // Out of date is better than nothing.
            Err(e) => (saved.ok_or(e)?, true),
        },
    };
    fetch_covers(&covers, &saved.songs);

    let tracks = library.snapshot()?.tracks;
    let owned = Owned::new(&tracks);
    let songs = saved
        .songs
        .into_iter()
        .map(|song| {
            let cover = song.cover.as_deref().map(|url| cover_file(&covers, url)).filter(|file| file.is_file());
            let downloaded = library.setting(&import::song_setting(&song.title, &song.artist));
            let track_id = downloaded
                .and_then(|path| tracks.iter().find(|track| track.path == path).map(|track| track.id))
                .or_else(|| owned.find(&song.title, &song.artist));
            ChartSong {
                cover: cover.map(|file| file.to_string_lossy().into_owned()),
                title: song.title,
                artist: song.artist,
                album: song.album,
                video: song.video,
                track_id,
            }
        })
        .collect();
    Ok(Chart { songs, fetched_at: saved.fetched_at, stale })
}

/// The library by bare title, to look chart songs up in.
struct Owned<'a>(HashMap<(String, BTreeSet<&'static str>), Vec<&'a Track>>);

impl<'a> Owned<'a> {
    fn new(tracks: &'a [Track]) -> Self {
        let mut by_title: HashMap<_, Vec<&Track>> = HashMap::new();
        for track in tracks {
            by_title.entry(import::title_key(&track.title)).or_default().push(track);
        }
        Owned(by_title)
    }

    fn find(&self, title: &str, artist: &str) -> Option<u64> {
        let named = |track: &&&Track| track.artist.as_deref().is_some_and(|a| import::same_artist(a, artist));
        self.0.get(&import::title_key(title))?.iter().find(named).map(|track| track.id)
    }
}

fn curl() -> Command {
    let program = std::env::var_os("OMAMUSIC_CURL").unwrap_or_else(|| "curl".into());
    let mut command = Command::new(program);
    command.args(["-sSfL", "--proto", "=https", "--proto-redir", "=https", "-A", "music-player"]);
    command.stdin(Stdio::null());
    command
}

/// Asks YouTube Music as its website does, with nobody signed in.
fn ask(endpoint: &str, country: &str, mut body: Value) -> Result<Value> {
    let country = if country == "global" { "us" } else { country };
    body["context"] = json!({"client": {
        "clientName": CLIENT.0, "clientVersion": CLIENT.1, "hl": "en", "gl": country.to_uppercase(),
    }});
    let mut command = curl();
    command.args(["--max-time", "20", "--max-filesize", "8000000", "-H", "Content-Type: application/json"]);
    command.args(["--data-binary", &body.to_string()]);
    command.arg(format!("https://music.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false"));
    let out = hide_console(&mut command).output().map_err(|e| anyhow!("cannot run curl: {e}"))?;
    if !out.status.success() {
        bail!("could not reach YouTube Music");
    }
    serde_json::from_slice(&out.stdout).context("YouTube Music sent something unreadable")
}

/// The chart's songs, in order. Those in `known` were looked up before and are not asked about.
fn fetch(playlist: &str, country: &str, known: &[Listed]) -> Result<Vec<Listed>> {
    let reply = ask("browse", country, json!({"browseId": format!("VL{playlist}")}))?;
    let mut songs: Vec<Listed> = rows(&reply).iter().filter_map(|row| ranked(row)).collect();
    if songs.is_empty() {
        bail!("YouTube Music sent no chart");
    }
    // Only those found on an album or moved to another upload; the rest are worth asking again.
    let settled = known.iter().filter(|song| song.album.is_some() || song.video != song.ranked);
    let known: HashMap<&str, &Listed> = settled.map(|song| (song.ranked.as_str(), song)).collect();
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Relaxed);
                    let Some(song) = songs.get(at) else { break };
                    let better = match known.get(song.ranked.as_str()) {
                        Some(known) => Some((*known).clone()),
                        None => on_album(song, country),
                    };
                    if let Some(better) = better {
                        found.lock().unwrap().push((at, better));
                    }
                }
            });
        }
    });
    for (at, song) in found.into_inner().unwrap() {
        songs[at] = song;
    }
    Ok(songs)
}

/// Every list row in a reply, however deeply the page nests it.
fn rows(reply: &Value) -> Vec<&Value> {
    let mut found = Vec::new();
    let mut waiting = vec![reply];
    while let Some(value) = waiting.pop() {
        match value {
            Value::Object(map) => match map.get("musicResponsiveListItemRenderer") {
                Some(row) => found.push(row),
                None => waiting.extend(map.values().rev()),
            },
            Value::Array(all) => waiting.extend(all.iter().rev()),
            _ => {}
        }
    }
    found
}

/// The text of one column of a row.
fn column(row: &Value, at: usize) -> Option<String> {
    let runs = row["flexColumns"][at]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array()?;
    let text: String = runs.iter().filter_map(|run| run["text"].as_str()).collect();
    Some(text).filter(|text| !text.is_empty())
}

fn video_of(row: &Value) -> Option<String> {
    let id = row["playlistItemData"]["videoId"].as_str()?;
    let plain = id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    plain.then(|| id.into())
}

/// The largest of a row's pictures.
fn picture_of(row: &Value) -> Option<&str> {
    let all = row["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"].as_array()?;
    all.last()?["url"].as_str()
}

/// A video's title without what only says that it is a video: "Song (Official Video) | Label".
fn tidy(title: &str) -> String {
    const CLUTTER: [&str; 8] = ["official", "video", "visualizer", "lyric", "lyrics", "lyrical", "audio", "edition"];
    let clutter = |inside: &str| {
        let inside = inside.to_lowercase();
        inside == "song"
            || inside.contains("full song")
            || inside.split(|c: char| !c.is_alphanumeric()).any(|word| CLUTTER.contains(&word))
    };
    let mut kept = String::new();
    let mut rest = title.split('|').next().unwrap_or(title);
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') { ')' } else { ']' };
        let Some(length) = rest[open..].find(close) else { break };
        kept.push_str(&rest[..open]);
        if !clutter(&rest[open + 1..open + length]) {
            kept.push_str(&rest[open..=open + length]);
        }
        rest = &rest[open + length + 1..];
    }
    kept.push_str(rest);
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if kept.is_empty() { title.into() } else { kept }
}

/// A row of the chart itself, which ranks videos.
fn ranked(row: &Value) -> Option<Listed> {
    let video = video_of(row)?;
    Some(Listed {
        ranked: video.clone(),
        video,
        title: tidy(&column(row, 0)?),
        artist: column(row, 1)?,
        album: None,
        cover: picture_of(row).map(String::from),
    })
}

/// The same song as its album has it. A lookup that fails leaves the chart's own entry.
fn on_album(song: &Listed, country: &str) -> Option<Listed> {
    let query = format!("{} {}", song.title, song.artist);
    let reply = ask("search", country, json!({"query": query, "params": SONGS_ONLY})).ok()?;
    rows(&reply).iter().take(5).find_map(|row| matched(song, row))
}

/// A search result, if it is the chart's song: same bare title, same kind of version and an
/// artist in common.
fn matched(song: &Listed, row: &Value) -> Option<Listed> {
    let title = column(row, 0)?;
    // "Artist • Album • 4:49"
    let about = column(row, 1)?;
    let mut parts = about.split(" • ");
    let (artist, album) = (parts.next()?, parts.next().filter(|_| parts.next().is_some()));
    if import::title_key(&title) != import::title_key(&song.title) || !import::same_artist(artist, &song.artist) {
        return None;
    }
    Some(Listed {
        ranked: song.ranked.clone(),
        video: video_of(row)?,
        title,
        artist: artist.into(),
        album: album.map(String::from),
        cover: picture_of(row).map(sized).or_else(|| song.cover.clone()),
    })
}

/// The same album picture, large enough for a large card.
fn sized(url: &str) -> String {
    match url.rsplit_once("=w") {
        Some((picture, _)) => format!("{picture}=w400-h400-l90-rj"),
        None => url.into(),
    }
}

/// Only Google's picture servers are fetched from, whatever a reply says.
fn is_googles(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|rest| rest.split_once('/')).map(|(host, _)| host);
    host.is_some_and(|host| host == "i.ytimg.com" || host.ends_with(".googleusercontent.com"))
}

fn cover_file(folder: &Path, url: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    folder.join(format!("{:016x}", hasher.finish()))
}

/// Gets the covers not yet saved, several at once. One that fails is left out.
fn fetch_covers(folder: &Path, songs: &[Listed]) {
    static ROUND: AtomicU64 = AtomicU64::new(0);
    let part = format!("part{}-{}", std::process::id(), ROUND.fetch_add(1, Relaxed));
    let wanted: BTreeSet<&str> = songs
        .iter()
        .filter_map(|song| song.cover.as_deref())
        .filter(|url| is_googles(url) && !cover_file(folder, url).is_file())
        .collect();
    if wanted.is_empty() {
        return;
    }
    let mut command = curl();
    command.args(["--max-time", "20", "--max-filesize", "2000000", "--remove-on-error", "--parallel"]);
    for url in &wanted {
        command.arg("-o").arg(cover_file(folder, url).with_extension(&part)).arg(url);
    }
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let _ = hide_console(&mut command).status();
    for url in wanted {
        let file = cover_file(folder, url);
        let _ = std::fs::rename(file.with_extension(&part), file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(title: &str, about: &str, video: &str) -> Value {
        let text =
            |text: &str| json!({"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": text}]}}});
        json!({"flexColumns": [text(title), text(about)], "playlistItemData": {"videoId": video},
            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails":
                [{"url": "https://yt3.googleusercontent.com/a=w120-h120-l90-rj"}]}}}})
    }

    #[test]
    fn takes_the_album_song_only_when_it_is_the_same_one() {
        let entry = ranked(&row("Guzarish", "Singer & Friend", "vvvvvvvvvvv")).unwrap();
        assert_eq!((entry.video.as_str(), entry.album.as_deref()), ("vvvvvvvvvvv", None));

        let song = matched(&entry, &row("Guzarish", "Singer • First Light • 4:49", "sssssssssss")).unwrap();
        assert_eq!((song.ranked.as_str(), song.video.as_str()), ("vvvvvvvvvvv", "sssssssssss"));
        assert_eq!(song.album.as_deref(), Some("First Light"));
        assert_eq!(song.cover.as_deref(), Some("https://yt3.googleusercontent.com/a=w400-h400-l90-rj"));
        // A single says nothing of an album, only how often it was played.
        assert_eq!(matched(&entry, &row("Guzarish", "Singer • 4:49", "sssssssssss")).unwrap().album, None);
        for other in [
            row("Guzarish (Live)", "Singer • x • 4:49", "sssssssssss"),
            row("Guzarish", "Somebody Else • x • 4:49", "sssssssssss"),
            row("Another", "Singer • x • 4:49", "sssssssssss"),
        ] {
            assert_eq!(matched(&entry, &other), None);
        }
        assert_eq!(ranked(&row("Bad", "A", "../../etc")), None);
    }

    #[test]
    fn takes_the_clutter_off_video_titles() {
        for (from, to) in [
            ("deja vu (Official Video)", "deja vu"),
            ("Sohnea (Full Song) | Miss Pooja Feat. Millind Gaba", "Sohnea"),
            ("Let It Snow (Official Music Video) (feat. Brian McKnight)", "Let It Snow (feat. Brian McKnight)"),
            ("Christmas (Baby Please Come Home) [Lyric Video]", "Christmas (Baby Please Come Home)"),
            ("Give It Away (Live)", "Give It Away (Live)"),
            ("(Official Video)", "(Official Video)"),
            ("Video Games", "Video Games"),
        ] {
            assert_eq!(tidy(from), to);
        }
    }

    #[test]
    fn finds_rows_however_deep_and_in_order() {
        let reply =
            json!({"a": [{"b": {"musicResponsiveListItemRenderer": 1}}, {"musicResponsiveListItemRenderer": 2}]});
        assert_eq!(rows(&reply), [&json!(1), &json!(2)]);
    }

    #[test]
    fn fetches_pictures_from_google_alone() {
        assert!(is_googles("https://yt3.googleusercontent.com/a"));
        assert!(is_googles("https://i.ytimg.com/vi/a/hqdefault.jpg"));
        for other in ["http://i.ytimg.com/a", "https://example.com/.googleusercontent.com/a", "file:///etc/passwd"] {
            assert!(!is_googles(other), "{other}");
        }
    }
}
