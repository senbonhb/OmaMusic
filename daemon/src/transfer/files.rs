//! M3U and PLS playlists.

use std::collections::BTreeMap;
use std::path::Path;

use super::{Song, location};

/// "Artist - Title", as both formats usually name a song.
fn named(label: &str) -> (Option<String>, Option<String>) {
    let some = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
    match label.split_once(" - ") {
        Some((artist, title)) => (some(artist), some(title)),
        None => (None, some(label)),
    }
}

pub(super) fn m3u(content: &str, folder: &Path) -> Vec<Song> {
    let mut songs = Vec::new();
    let mut label = None;
    for line in content.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            label = info.split_once(',').map(|(_, label)| label);
        } else if !line.is_empty() && !line.starts_with('#') {
            let (artist, title) = label.take().map(named).unwrap_or_default();
            if let Some(path) = location(line, folder) {
                songs.push(Song { path: Some(path), title, artist, ..Song::default() });
            }
        }
    }
    songs
}

pub(super) fn pls(content: &str, folder: &Path) -> Vec<Song> {
    let mut songs: BTreeMap<u32, Song> = BTreeMap::new();
    let mut labels = BTreeMap::new();
    for line in content.lines() {
        let Some((key, value)) = line.trim().split_once('=') else { continue };
        let numbered = |prefix: &str| key.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok());
        if let Some(n) = numbered("File") {
            if let Some(path) = location(value, folder) {
                songs.insert(n, Song { path: Some(path), ..Song::default() });
            }
        } else if let Some(n) = numbered("Title") {
            labels.insert(n, named(value));
        }
    }
    for (n, (artist, title)) in labels {
        if let Some(song) = songs.get_mut(&n) {
            (song.artist, song.title) = (artist, title);
        }
    }
    songs.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_formats() {
        let song = |path: &str, artist: Option<&str>, title: Option<&str>| Song {
            path: Some(path.into()),
            artist: artist.map(String::from),
            title: title.map(String::from),
            ..Song::default()
        };
        let folder = Path::new("/m");
        let list = "\u{feff}#EXTM3U\r\n#EXTINF:61,Band - One\r\na.flac\r\n\r\n/x/b.mp3\r\n";
        assert_eq!(m3u(list, folder), [song("/m/a.flac", Some("Band"), Some("One")), song("/x/b.mp3", None, None)]);
        let list = "[playlist]\nTitle2=Two\nFile2=b.mp3\nFile1=a.flac\nTitle1=Band - One\nNumberOfEntries=2\n";
        assert_eq!(
            pls(list, folder),
            [song("/m/a.flac", Some("Band"), Some("One")), song("/m/b.mp3", None, Some("Two"))]
        );
    }
}
