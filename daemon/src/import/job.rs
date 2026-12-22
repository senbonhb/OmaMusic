//! Turns a link into the list of songs to save.

use anyhow::Result;

use super::link::Link;
use super::{spotify, ytdlp};

/// What a link asks for.
pub(super) struct Job {
    /// Folder under the music folder.
    pub source: &'static str,
    /// Identifies the playlist across imports; `None` for a single song.
    pub list: Option<String>,
    pub name: String,
    pub songs: Vec<Song>,
    pub note: Option<String>,
}

pub(super) struct Song {
    /// Names it if it has to be skipped.
    pub label: String,
    pub wanted: Wanted,
}

pub(super) enum Wanted {
    Video(String),
    Spotify(spotify::Track),
}

impl Job {
    pub fn read(link: &Link) -> Result<Self> {
        match link {
            Link::YouTube(url) => {
                let listing = ytdlp::list(url)?;
                let (list, name) = match listing.playlist {
                    Some((id, title)) => (Some(id), title),
                    None => (None, listing.entries[0].title.clone()),
                };
                let songs =
                    listing.entries.into_iter().map(|e| Song { label: e.title, wanted: Wanted::Video(e.id) }).collect();
                Ok(Job { source: "YouTube", list, name, songs, note: None })
            }
            Link::Spotify { kind, id } => {
                let listing = spotify::list(kind, id)?;
                let note = (listing.tracks.len() >= spotify::LIMIT)
                    .then(|| format!("Spotify only shows the first {} songs of a long list.", spotify::LIMIT));
                let songs = listing
                    .tracks
                    .into_iter()
                    .map(|t| Song { label: t.title.clone(), wanted: Wanted::Spotify(t) })
                    .collect();
                let list = (!listing.is_single).then(|| format!("spotify:{id}"));
                Ok(Job { source: "Spotify", list, name: listing.title, songs, note })
            }
        }
    }
}
