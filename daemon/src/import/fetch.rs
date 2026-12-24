//! Gets one song onto disk.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::SeqCst;

use anyhow::{Result, bail};

use super::matching::{self, Mismatch};
use super::{CANCELLED, spotify, ytdlp};

/// The video on YouTube Music holding the same recording.
pub(super) fn find_on_youtube(track: &spotify::Track) -> Result<String> {
    let artist = track.artists.first().map_or("", String::as_str);
    let results = ytdlp::search(&format!("{} {artist}", track.title))?;
    let mut closest = Mismatch::Title;
    let mut failure = None;
    let mut best: Option<(u64, String)> = None;
    // Looking a result up takes seconds, so only those with the right title are.
    for result in results.iter().filter(|r| matching::same_title(&track.title, &r.title)).take(5) {
        if CANCELLED.load(SeqCst) {
            bail!("cancelled");
        }
        let candidate = match ytdlp::details(&result.id) {
            Ok(candidate) => candidate,
            Err(e) => {
                failure = Some(e);
                continue;
            }
        };
        match matching::check(track, &candidate) {
            Ok(off) => {
                if best.as_ref().is_none_or(|(least, _)| off < *least) {
                    best = Some((off, candidate.id));
                }
                if off <= 1000 {
                    break;
                }
            }
            Err(why) if why.nearer_than(closest) => closest = why,
            Err(_) => {}
        }
    }
    match best {
        Some((_, id)) => Ok(id),
        // A lookup that failed explains more than "no title matched".
        None => Err(failure.filter(|_| closest == Mismatch::Title).unwrap_or_else(|| anyhow::anyhow!("{closest}"))),
    }
}

/// The file of one video in `folder`, downloading it if need be.
pub(super) fn download(video: &str, folder: &Path) -> Result<PathBuf> {
    fetch(video, folder, None)
}

/// The same, filed under a chart's names for the song and with a square cover.
pub(super) fn download_as(video: &str, folder: &Path, title: &str, artist: &str) -> Result<PathBuf> {
    fetch(video, folder, Some((title, artist)))
}

fn fetch(video: &str, folder: &Path, names: Option<(&str, &str)>) -> Result<PathBuf> {
    if let Some(file) = find(folder, video) {
        return Ok(file);
    }
    // A missing cover must not cost the song, so look for the file either way.
    let downloaded = ytdlp::download(video, folder, names);
    find(folder, video).ok_or_else(|| downloaded.err().unwrap_or_else(|| anyhow::anyhow!("no audio was saved")))
}

/// The file already saved for a video.
fn find(folder: &Path, id: &str) -> Option<PathBuf> {
    let suffix = format!("[{id}].m4a");
    let entries = std::fs::read_dir(folder).ok()?;
    entries.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(&suffix))
}
