//! Saves what a YouTube or Spotify link lists as local files, and mirrors a
//! playlist into the library under the same name and order. The audio always
//! comes from YouTube; Spotify only says which songs.

mod link;
mod matching;
mod process;
mod spotify;
mod ytdlp;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use omamusic_protocol::ImportStatus;

use crate::library::Library;
use link::Link;
use matching::Mismatch;

static CANCELLED: AtomicBool = AtomicBool::new(false);

/// Stops the import in progress, if any.
pub fn cancel() {
    CANCELLED.store(true, SeqCst);
    process::kill();
}

#[derive(Clone)]
pub struct Importer {
    library: Library,
    status: Arc<Mutex<Option<ImportStatus>>>,
}

impl Importer {
    pub fn new(library: Library) -> Self {
        Importer { library, status: Arc::default() }
    }

    /// The import in progress, or the outcome of the last one.
    pub fn status(&self) -> Option<ImportStatus> {
        self.status.lock().unwrap().clone()
    }

    /// Begins in the background; follow it with `status`.
    pub fn start(&self, url: &str) -> Result<()> {
        let link = link::check(url)?;
        let mut status = self.status.lock().unwrap();
        if status.as_ref().is_some_and(|s| s.running) {
            bail!("an import is already running");
        }
        *status = Some(ImportStatus { running: true, ..Default::default() });
        drop(status);
        CANCELLED.store(false, SeqCst);

        let importer = self.clone();
        std::thread::spawn(move || {
            let outcome = importer.run(&link);
            importer.update(|s| {
                s.running = false;
                // Stopping on request is not a failure.
                if let Err(e) = outcome
                    && !CANCELLED.load(SeqCst)
                {
                    s.error = Some(format!("{e:#}"));
                }
            });
        });
        Ok(())
    }

    fn update(&self, change: impl FnOnce(&mut ImportStatus)) {
        if let Some(status) = self.status.lock().unwrap().as_mut() {
            change(status);
        }
    }

    fn run(&self, link: &Link) -> Result<()> {
        let job = Job::read(link)?;
        let root = downloads_root()?.join(job.source);
        let name = Some(link::folder_name(&job.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Playlist".into());
        let name = if job.list.is_some() { name } else { "Singles".into() };
        let folder = match job.list.as_ref().and_then(|id| self.library.setting(&format!("import-folder:{id}"))) {
            Some(known) => PathBuf::from(known),
            None => root.join(name),
        };
        std::fs::create_dir_all(&folder).with_context(|| format!("cannot create {}", folder.display()))?;
        let folder = folder.canonicalize()?;
        // Files outside every library folder would be dropped by the next scan.
        self.library.ensure_covered(&folder)?;

        let playlist = match &job.list {
            Some(id) => {
                self.library.save_setting(&format!("import-folder:{id}"), &folder.to_string_lossy());
                Some(self.library.imported_playlist(id, &job.name)?)
            }
            None => None,
        };
        self.update(|s| {
            s.name = job.name.clone();
            s.total = job.songs.len() as u32;
            s.note = job.note.clone();
        });

        let mut fetched = Vec::new();
        for song in &job.songs {
            if CANCELLED.load(SeqCst) {
                break;
            }
            let result = self.fetch(&song.wanted, &folder);
            // A download stopped midway is not a failed song.
            if CANCELLED.load(SeqCst) {
                break;
            }
            match result {
                Ok(id) => {
                    fetched.push(id);
                    if let Some(playlist) = playlist {
                        // Entries not reached yet stay where a previous import put them.
                        self.library.merge_playlist(playlist, &fetched, None)?;
                    }
                }
                Err(e) => self.update(|s| s.failed.push(format!("{}: {e:#}", song.label))),
            }
            self.update(|s| s.done += 1);
        }
        let _ = std::fs::remove_dir_all(folder.join(".partial"));
        if let Some(playlist) = playlist
            && !fetched.is_empty()
            && !CANCELLED.load(SeqCst)
        {
            // Now drop songs that left the source playlist. Their files stay.
            self.library.merge_playlist(playlist, &fetched, Some(&folder))?;
        }
        Ok(())
    }

    /// Puts one song in `folder`, unless it is there already, and indexes it.
    fn fetch(&self, wanted: &Wanted, folder: &Path) -> Result<u64> {
        match wanted {
            Wanted::Video(id) => self.save(id, folder),
            Wanted::Spotify(track) => {
                // Remembered, so a second import does not have to search again.
                let key = format!("import-file:{}:{}", track.id, folder.display());
                if let Some(file) = self.library.setting(&key).map(PathBuf::from).filter(|f| f.is_file()) {
                    return self.library.index(&file);
                }
                let id = self.library.index(&download(&find_on_youtube(track)?, folder)?)?;
                if let Some(path) = self.library.tracks_by_id(&[id])?.first().map(|t| t.path.clone()) {
                    self.library.save_setting(&key, &path);
                }
                Ok(id)
            }
        }
    }

    fn save(&self, video: &str, folder: &Path) -> Result<u64> {
        self.library.index(&download(video, folder)?)
    }
}

/// What a link asks for.
struct Job {
    /// Folder under the music folder.
    source: &'static str,
    /// Identifies the playlist across imports; `None` for a single song.
    list: Option<String>,
    name: String,
    songs: Vec<Song>,
    note: Option<String>,
}

struct Song {
    /// Names it if it has to be skipped.
    label: String,
    wanted: Wanted,
}

enum Wanted {
    Video(String),
    Spotify(spotify::Track),
}

impl Job {
    fn read(link: &Link) -> Result<Self> {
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

/// The video on YouTube Music holding the same recording.
fn find_on_youtube(track: &spotify::Track) -> Result<String> {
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
fn download(video: &str, folder: &Path) -> Result<PathBuf> {
    if let Some(file) = find(folder, video) {
        return Ok(file);
    }
    // A missing cover must not cost the song, so look for the file either way.
    let downloaded = ytdlp::download(video, folder);
    find(folder, video).ok_or_else(|| downloaded.err().unwrap_or_else(|| anyhow::anyhow!("no audio was saved")))
}

/// The music folder; each source has its own folder inside.
pub(crate) fn downloads_root() -> Result<PathBuf> {
    let music = std::env::var_os("OMAMUSIC_MUSIC_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Music")));
    music.context("HOME is not set")
}

/// The file already saved for a video.
fn find(folder: &Path, id: &str) -> Option<PathBuf> {
    let suffix = format!("[{id}].m4a");
    let entries = std::fs::read_dir(folder).ok()?;
    entries.flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(&suffix))
}
