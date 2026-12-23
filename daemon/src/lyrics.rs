//! Words for the song that is playing: the listener's own files first, then LRCLIB.
//! Music files are only read.

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use omamusic_protocol::{Lyrics, LyricsLine, Track};
use serde_json::Value;

use crate::library::Library;
use crate::paths::hide_console;

const SERVICE: &str = "https://lrclib.net/api";
/// How far a result's length may be from the file's, in seconds.
const SAME_LENGTH: f64 = 3.0;
const MAX_FILE: u64 = 1 << 20;

/// Lyrics for `track`. With `online` off, only files and earlier downloads are used.
pub fn find(library: &Library, track: &Track, online: bool) -> Result<Lyrics> {
    let found = |mut lyrics: Lyrics| {
        lyrics.path = track.path.clone();
        lyrics
    };
    if let Some(text) = own_text(Path::new(&track.path)) {
        return Ok(found(parse(&text)));
    }
    // Too little to tell songs apart without an artist.
    let Some(artist) = track.artist.as_deref() else { return Ok(found(Lyrics::default())) };
    let seconds = track.duration_ms.map(|ms| (ms + 500) / 1000);
    let song = serde_json::to_string(&(&track.title, artist, &track.album, seconds))?;
    if let Some(reply) = library.cached_lyrics(&song) {
        return Ok(found(from_reply(&serde_json::from_str(&reply)?)));
    }
    if !online {
        return Ok(found(Lyrics::default()));
    }
    let reply = fetch(&track.title, artist, track.album.as_deref(), seconds)?;
    library.cache_lyrics(&song, &reply.to_string());
    Ok(found(from_reply(&reply)))
}

/// A `.lrc` file beside the song, else the words stored in its tags.
fn own_text(path: &Path) -> Option<String> {
    let beside = path.with_extension("lrc");
    let small = std::fs::metadata(&beside).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE);
    let text = small.then(|| std::fs::read_to_string(&beside).ok()).flatten().or_else(|| {
        let file = lofty::read_from_path(path).ok()?;
        let tag = file.primary_tag().or_else(|| file.first_tag())?;
        tag.get_string(ItemKey::Lyrics).or_else(|| tag.get_string(ItemKey::UnsyncLyrics)).map(String::from)
    })?;
    (!text.trim().is_empty()).then_some(text)
}

/// The service's record for a song, or `null` if it has none.
fn fetch(title: &str, artist: &str, album: Option<&str>, seconds: Option<u64>) -> Result<Value> {
    let mut exact = vec![format!("track_name={title}"), format!("artist_name={artist}")];
    exact.extend(album.map(|a| format!("album_name={a}")));
    exact.extend(seconds.map(|s| format!("duration={s}")));
    if let Some(record) = get("get", &exact)? {
        return Ok(record);
    }
    // Looser: the first-named artist, any album, and a length close to ours.
    let first = artist.split(", ").next().unwrap_or(artist);
    let results = get("search", &[format!("track_name={title}"), format!("artist_name={first}")])?;
    let close = |r: &&Value| {
        seconds.is_none_or(|s| r["duration"].as_f64().is_some_and(|d| (d - s as f64).abs() <= SAME_LENGTH))
    };
    let results: Vec<&Value> = results.iter().flat_map(|v| v.as_array().into_iter().flatten()).filter(close).collect();
    let timed = results.iter().find(|r| r["syncedLyrics"].is_string());
    Ok(timed.or(results.first()).map_or(Value::Null, |r| (*r).clone()))
}

/// `None` when the service has nothing under that name.
fn get(endpoint: &str, fields: &[String]) -> Result<Option<Value>> {
    // Not `import::process`: a lyrics lookup must not disturb an import's cancel button.
    let program = std::env::var_os("OMAMUSIC_CURL").unwrap_or_else(|| "curl".into());
    let mut command = Command::new(program);
    command.args(["-sS", "--proto", "=https", "--max-time", "10", "--max-filesize", "2000000"]);
    command.args(["-A", "music-player", "-w", "\n%{http_code}", "-G"]);
    for field in fields {
        command.args(["--data-urlencode", field]);
    }
    let out = hide_console(&mut command)
        .arg(format!("{SERVICE}/{endpoint}"))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| anyhow!("cannot run curl: {e}"))?;
    if !out.status.success() {
        bail!("could not reach the lyrics service");
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, status) = text.rsplit_once('\n').context("no reply from the lyrics service")?;
    match status {
        "200" => Ok(Some(serde_json::from_str(body).context("the lyrics service sent something unreadable")?)),
        "404" => Ok(None),
        _ => bail!("the lyrics service answered with error {status}"),
    }
}

fn from_reply(record: &Value) -> Lyrics {
    if record["instrumental"] == true {
        return Lyrics { instrumental: true, ..Lyrics::default() };
    }
    let text = record["syncedLyrics"].as_str().or_else(|| record["plainLyrics"].as_str());
    text.map(parse).unwrap_or_default()
}

/// LRC (`[mm:ss.xx]words`) or plain text.
fn parse(text: &str) -> Lyrics {
    let mut timed: Vec<(i64, String)> = Vec::new();
    let mut plain = Vec::new();
    let mut offset = 0;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        let mut is_tag = false;
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(at) = timestamp(tag) {
                times.push(at);
            } else if let Some(value) = tag.strip_prefix("offset:") {
                offset = value.trim().parse().unwrap_or(0);
                is_tag = true;
            } else if ["ar:", "ti:", "al:", "au:", "by:", "re:", "ve:", "length:"].iter().any(|p| tag.starts_with(p)) {
                is_tag = true;
            } else {
                // Words in brackets, such as "[Chorus]".
                break;
            }
            rest = after.trim_start();
        }
        if times.is_empty() {
            if !is_tag {
                plain.push(rest.to_string());
            }
        } else {
            let words = without_word_times(rest);
            timed.extend(times.into_iter().map(|at| (at, words.clone())));
        }
    }
    let lines = if timed.is_empty() {
        plain.into_iter().map(|text| LyricsLine { at_ms: None, text }).collect()
    } else {
        timed.sort_by_key(|(at, _)| *at);
        // A positive offset means the words should appear sooner.
        timed.into_iter().map(|(at, text)| LyricsLine { at_ms: Some((at - offset).max(0) as u64), text }).collect()
    };
    Lyrics { lines, ..Lyrics::default() }
}

/// Milliseconds from `mm:ss`, `mm:ss.x` and so on.
fn timestamp(tag: &str) -> Option<i64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: f64 = seconds.parse().ok().filter(|s| (0.0..60.0).contains(s))?;
    Some(i64::from(minutes) * 60_000 + (seconds * 1000.0).round() as i64)
}

/// Drops the `<mm:ss.xx>` marks some files put before each word.
fn without_word_times(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        match after.split_once('>') {
            Some((tag, tail)) if timestamp(tag).is_some() => rest = tail,
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<(Option<u64>, String)> {
        parse(text).lines.into_iter().map(|l| (l.at_ms, l.text)).collect()
    }

    #[test]
    fn reads_timed_and_plain_text() {
        let timed = "[ti:Song]\n[offset:500]\n[00:12.5][01:00]<00:12.50>Again <00:13.00>now\n[00:05.00]\n";
        assert_eq!(
            lines(timed),
            [(Some(4_500), "".into()), (Some(12_000), "Again now".into()), (Some(59_500), "Again now".into())]
        );
        assert_eq!(
            lines("[Chorus]\n\nI <3 it"),
            [(None, "[Chorus]".into()), (None, "".into()), (None, "I <3 it".into())]
        );
    }
}
