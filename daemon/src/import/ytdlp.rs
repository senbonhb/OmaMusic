//! The `yt-dlp` program: listing a link and fetching one video's audio.

use std::path::Path;
use std::process::Output;

use anyhow::{Context, Result, bail};
use omamusic_protocol::Video;
use serde_json::Value;

use super::link;
use super::matching::Candidate;
use super::process;

const MAX_ENTRIES: &str = "500";
/// AAC plays here without re-encoding; stereo, because "best" may be a 5.1 mix.
const FORMAT: &str = "bestaudio[acodec^=mp4a][audio_channels<=2]/bestaudio[acodec^=mp4a]";

type Runner = fn(&str, &str, &[&str]) -> Result<Output>;

fn run(args: &[&str]) -> Result<String> {
    call(process::run, args)
}

fn call(runner: Runner, args: &[&str]) -> Result<String> {
    let common = ["--ignore-config", "--js-runtimes", "node", "--socket-timeout", "30"];
    let out = runner("yt-dlp", "OMAMUSIC_YTDLP", &[&common[..], args].concat())?;
    if !out.status.success() {
        let errors = String::from_utf8_lossy(&out.stderr);
        let last = errors.lines().rev().find(|l| l.starts_with("ERROR:")).unwrap_or("yt-dlp failed");
        bail!("{}", last.trim_start_matches("ERROR: ").chars().take(200).collect::<String>());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub struct Entry {
    pub id: String,
    pub title: String,
}

pub struct Listing {
    /// `None` for a single video.
    pub playlist: Option<(String, String)>,
    pub entries: Vec<Entry>,
}

fn entry(v: &Value) -> Option<Entry> {
    let id = v["id"].as_str().filter(|id| link::is_id(id))?;
    let title = v["title"].as_str().unwrap_or(id);
    Some(Entry { id: id.into(), title: title.into() })
}

pub fn list(url: &str) -> Result<Listing> {
    let json = run(&["--flat-playlist", "--playlist-end", MAX_ENTRIES, "-J", "--", url])?;
    let root: Value = serde_json::from_str(&json).context("unreadable reply from yt-dlp")?;
    let listing = if root["_type"] == "playlist" {
        let id = root["id"].as_str().context("the playlist has no id")?;
        let title = root["title"].as_str().unwrap_or(id);
        let entries = root["entries"].as_array().map(|all| all.iter().filter_map(entry).collect()).unwrap_or_default();
        Listing { playlist: Some((id.into(), title.into())), entries }
    } else {
        Listing { playlist: None, entries: entry(&root).into_iter().collect() }
    };
    if listing.entries.is_empty() {
        bail!("nothing to download at that link");
    }
    Ok(listing)
}

/// Makes yt-dlp tag a file with these names, whatever the video calls itself.
fn named(title: &str, artist: &str) -> Vec<String> {
    // A replacement is read by Python's regular expressions, to which `\` is special.
    let (title, artist) = (title.replace('\\', r"\\"), artist.replace('\\', r"\\"));
    let all = "(?s)^.*$";
    // The `meta_` fields are what end up in the file; `title` also names it.
    let args = [
        ["--parse-metadata", "title:%(meta_title)s"].as_slice(),
        &["--replace-in-metadata", "meta_title", all, &title],
        &["--parse-metadata", "id:%(meta_artist)s"],
        &["--replace-in-metadata", "meta_artist", all, &artist],
        &["--replace-in-metadata", "title", all, &title],
        // Album art comes as a wide picture with the square in the middle.
        &["--ppa", "ThumbnailsConvertor+ffmpeg_o:-vf \"crop='min(iw,ih)':'min(iw,ih)'\""],
    ];
    args.concat().into_iter().map(String::from).collect()
}

/// Saves the audio of one video in `folder`, with tags and cover art. `names` are a title and
/// artist to use instead of the video's own.
pub fn download(id: &str, folder: &Path, names: Option<(&str, &str)>) -> Result<()> {
    let folder = folder.to_str().context("folder name is not valid UTF-8")?;
    let url = format!("https://www.youtube.com/watch?v={id}");
    let names = names.map_or_else(Vec::new, |(title, artist)| named(title, artist));
    let mut args = vec![
        "--no-playlist",
        "-f",
        FORMAT,
        "--embed-metadata",
        // Chapter tracks make ffmpeg fail when it adds the cover.
        "--no-embed-chapters",
        "--embed-thumbnail",
        "--convert-thumbnails",
        "jpg",
        "--no-mtime",
        // Unfinished files stay in a hidden folder the library does not scan.
        "-P",
        folder,
        "-P",
        "temp:.partial",
        "-o",
        "%(title).150B [%(id)s].%(ext)s",
    ];
    args.extend(names.iter().map(String::as_str));
    args.extend(["--", url.as_str()]);
    run(&args)?;
    Ok(())
}

/// Official song results on YouTube Music: ids and titles only.
pub fn search(query: &str) -> Result<Vec<Entry>> {
    let mut url = String::from("https://music.youtube.com/search?q=");
    for byte in query.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => url.push(char::from(byte)),
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url.push_str("#songs");
    let json = run(&["--flat-playlist", "--playlist-end", "8", "-J", "--", &url])?;
    let root: Value = serde_json::from_str(&json).context("unreadable reply from yt-dlp")?;
    Ok(root["entries"].as_array().map(|all| all.iter().filter_map(entry).collect()).unwrap_or_default())
}

/// The first results of an ordinary YouTube search, which names the channel and length.
pub fn videos(query: &str) -> Result<Vec<Video>> {
    let search = format!("ytsearch12:{query}");
    // Leaves a running import's cancel alone.
    let json = call(process::run_aside, &["--flat-playlist", "-J", "--", &search])?;
    let root: Value = serde_json::from_str(&json).context("unreadable reply from yt-dlp")?;
    let video = |v: &Value| {
        let found = entry(v)?;
        Some(Video {
            url: format!("https://www.youtube.com/watch?v={}", found.id),
            title: found.title,
            channel: v["channel"].as_str().map(String::from),
            seconds: v["duration"].as_f64().map(|seconds| seconds as u32),
        })
    };
    Ok(root["entries"].as_array().map(|all| all.iter().filter_map(video).collect()).unwrap_or_default())
}

/// What one video says about the song in it.
pub fn details(id: &str) -> Result<Candidate> {
    let url = format!("https://www.youtube.com/watch?v={id}");
    let json = run(&["--no-playlist", "-J", "--", &url])?;
    let v: Value = serde_json::from_str(&json).context("unreadable reply from yt-dlp")?;
    let text = |key: &str| v[key].as_str();
    let artists = match v["artists"].as_array() {
        Some(all) => all.iter().filter_map(|a| a.as_str().map(String::from)).collect(),
        None => text("artist")
            .or_else(|| text("channel").map(|c| c.trim_end_matches(" - Topic")))
            .map(String::from)
            .into_iter()
            .collect(),
    };
    Ok(Candidate {
        id: id.into(),
        title: text("track").or_else(|| text("title")).context("the video has no title")?.into(),
        artists,
        duration_ms: (v["duration"].as_f64().context("the video has no length")? * 1000.0) as u64,
    })
}
