//! Brings playlists, ratings and play counts over from other players. Only songs already in
//! the library (or lying in one of its folders) are matched; nothing is copied or moved.

mod files;
mod strawberry;
mod xml;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use omamusic_protocol::Track;

use crate::audio::probe::is_allowed;
use crate::library::Library;

/// Far more than any real playlist or library file.
const MAX_FILE: u64 = 256 << 20;

/// A song as another player knows it.
#[derive(Debug, Default, PartialEq)]
struct Song {
    path: Option<PathBuf>,
    title: Option<String>,
    artist: Option<String>,
    /// 1 to 5.
    stars: Option<u8>,
    plays: u32,
}

#[derive(Debug, Default, PartialEq)]
struct Found {
    songs: Vec<Song>,
    /// Each with its songs as places in `songs`.
    playlists: Vec<(String, Vec<usize>)>,
}

/// Whether `path` looks like something `import` reads.
pub fn reads(path: &Path) -> bool {
    ["m3u", "m3u8", "pls", "xml", "db"].iter().any(|known| has_extension(path, known))
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn text(path: &Path) -> Result<String> {
    if std::fs::metadata(path)?.len() > MAX_FILE {
        bail!("too large to be a playlist");
    }
    // Old playlists are often not UTF-8; a few odd letters beat refusing the file.
    Ok(String::from_utf8_lossy(&std::fs::read(path)?).into_owned())
}

fn parse(path: &Path) -> Result<Found> {
    if has_extension(path, "db") {
        strawberry::read(path)
    } else if has_extension(path, "xml") {
        xml::read(path)
    } else {
        let folder = path.parent().unwrap_or(Path::new("/"));
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let content = text(path)?;
        let songs =
            if has_extension(path, "pls") { files::pls(&content, folder) } else { files::m3u(&content, folder) };
        let all = (0..songs.len()).collect();
        Ok(Found { songs, playlists: vec![(name, all)] })
    }
}

/// A plain path, or what a `file:` address points at.
fn location(written: &str, folder: &Path) -> Option<PathBuf> {
    let written = written.trim();
    let path = match written.strip_prefix("file://") {
        Some(rest) => {
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            PathBuf::from(OsString::from_vec(unescape(rest)))
        }
        // Other addresses, such as radio streams, are not songs on disk.
        None if written.contains("://") => return None,
        None => PathBuf::from(written),
    };
    if path.as_os_str().is_empty() {
        return None;
    }
    let path = folder.join(path);
    // A list written on Windows.
    match path.to_str() {
        Some(text) if text.contains('\\') && !path.exists() => Some(folder.join(written.replace('\\', "/"))),
        _ => Some(path),
    }
}

/// Undoes `%20` and the like.
fn unescape(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let coded = match (first, after) {
            (b'%', [high, low, ..]) => {
                let digit = |b: u8| char::from(b).to_digit(16);
                digit(*high).zip(digit(*low)).map(|(high, low)| (high * 16 + low) as u8)
            }
            _ => None,
        };
        bytes.push(coded.unwrap_or(*first));
        rest = &after[if coded.is_some() { 2 } else { 0 }..];
    }
    bytes
}

fn fold(text: &str) -> String {
    text.trim().to_lowercase()
}

/// Finds the library's copy of a song from elsewhere: by where it is, then by title and
/// artist, then by a file name only one song has. The last two work for a list from
/// another computer.
struct Matcher<'a> {
    paths: HashMap<&'a Path, &'a Track>,
    songs: HashMap<(String, String), &'a Track>,
    names: HashMap<String, Option<&'a Track>>,
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name().map(|name| name.to_string_lossy().to_lowercase())
}

impl<'a> Matcher<'a> {
    fn new(tracks: &'a [Track]) -> Self {
        let mut matcher = Matcher { paths: HashMap::new(), songs: HashMap::new(), names: HashMap::new() };
        for track in tracks {
            let path = Path::new(&track.path);
            matcher.paths.insert(path, track);
            if let Some(artist) = &track.artist {
                matcher.songs.entry((fold(&track.title), fold(artist))).or_insert(track);
            }
            if let Some(name) = file_name(path) {
                matcher.names.entry(name).and_modify(|only| *only = None).or_insert(Some(track));
            }
        }
        matcher
    }

    fn find(&self, song: &Song) -> Option<&'a Track> {
        let by_path = || self.paths.get(song.path.as_deref()?).copied();
        let by_tags = || {
            let key = (fold(song.title.as_deref()?), fold(song.artist.as_deref()?));
            self.songs.get(&key).copied()
        };
        let by_name = || self.names.get(&file_name(song.path.as_deref()?)?).copied().flatten();
        by_path().or_else(by_tags).or_else(by_name)
    }
}

/// Reads the file at `path` and reports in words what came over.
pub fn import(library: &Library, path: &Path) -> Result<String> {
    let found = parse(path)?;
    if found.songs.is_empty() {
        bail!("no songs or playlists found in it");
    }
    // Songs in a chosen folder that the next scan has not reached yet.
    let folders = library.snapshot()?.folders;
    for song in &found.songs {
        let Some(path) = &song.path else { continue };
        if is_allowed(path)
            && path.is_file()
            && folders.iter().any(|folder| path.starts_with(folder))
            && library.indexed(path)?.is_none()
            && let Err(e) = library.index(path)
        {
            eprintln!("skipping {}: {e:#}", path.display());
        }
    }

    let tracks = library.snapshot()?.tracks;
    let matcher = Matcher::new(&tracks);
    let matched: Vec<Option<&Track>> = found.songs.iter().map(|song| matcher.find(song)).collect();

    let mut lists = 0;
    let mut listed = HashSet::new();
    let mut missing = Vec::new();
    for (name, places) in &found.playlists {
        let mut ids = Vec::new();
        for &place in places {
            match matched[place] {
                // A playlist cannot hold one song twice over after a merge.
                Some(track) if !ids.contains(&track.id) => ids.push(track.id),
                Some(_) => {}
                None => missing.push(label(&found.songs[place])),
            }
        }
        if ids.is_empty() {
            continue;
        }
        let id = library.imported_playlist(&format!("file:{}:{name}", path.display()), name)?;
        library.merge_playlist(id, &ids, None)?;
        lists += 1;
        listed.extend(ids);
    }

    let brought: Vec<(&Track, Option<u8>, u32)> = found
        .songs
        .iter()
        .zip(&matched)
        .filter(|(song, _)| song.stars.is_some() || song.plays > 0)
        .filter_map(|(song, track)| track.map(|track| (track, song.stars, song.plays)))
        .collect();
    library.bring_over(&brought)?;

    let mut report = format!("Imported {} with {}.", count(lists, "playlist"), count(listed.len(), "song"));
    let rated = brought.iter().filter(|(_, stars, _)| stars.is_some()).count();
    let counted = brought.iter().filter(|(_, _, plays)| *plays > 0).count();
    if rated > 0 {
        report.push_str(&format!(" Brought over {}.", count(rated, "rating")));
    }
    if counted > 0 {
        report.push_str(&format!(" Brought over play counts for {}.", count(counted, "song")));
    }
    if !missing.is_empty() {
        missing.dedup();
        let some = missing.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let more = if missing.len() > 3 { ", …" } else { "" };
        report.push_str(&format!(
            " {} not in your library (add their folder, then import again): {some}{more}",
            count(missing.len(), "song")
        ));
    }
    Ok(report)
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn label(song: &Song) -> String {
    song.title
        .clone()
        .or_else(|| song.path.as_deref().and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned())))
        .unwrap_or_else(|| "a song".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_paths_become_paths() {
        let folder = Path::new("/lists");
        let at = |written| location(written, folder);
        assert_eq!(at("file:///m/A%20B%C3%A9.flac"), Some("/m/A Bé.flac".into()));
        assert_eq!(at("file://localhost/m/100%.flac"), Some("/m/100%.flac".into()));
        assert_eq!(at("../m/a.flac"), Some("/lists/../m/a.flac".into()));
        assert_eq!(at("Band\\a.flac"), Some("/lists/Band/a.flac".into()));
        assert_eq!(at("http://radio.test/stream"), None);
    }
}
