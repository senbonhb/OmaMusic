//! Saves what a YouTube or Spotify link lists as local files, and mirrors a
//! playlist into the library under the same name and order. The audio always
//! comes from YouTube; Spotify only says which songs.

mod fetch;
mod job;
mod link;
mod matching;
mod process;
mod spotify;
mod ytdlp;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use omamusic_protocol::{ImportStatus, Video};

use crate::library::Library;
use crate::paths::music_dir;
use fetch::{download, download_as, find_on_youtube};
use job::{Job, Wanted};
use link::Link;
pub use matching::{same_artist, split as title_key};

static CANCELLED: AtomicBool = AtomicBool::new(false);

/// Looks for a song on YouTube.
pub fn search_videos(query: &str) -> Result<Vec<Video>> {
    let query: String = query.trim().chars().take(200).collect();
    if query.is_empty() {
        bail!("type a song to look for");
    }
    ytdlp::videos(&query)
}

/// Where the file downloaded for a chart song is remembered.
pub fn song_setting(title: &str, artist: &str) -> String {
    format!("chart-file:{}|{}", title.to_lowercase(), artist.to_lowercase())
}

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
        self.spawn(move |importer| importer.run(&link))
    }

    /// Downloads one chart song, filed under the names given, in the background like `start`.
    pub fn start_song(&self, title: &str, artist: &str, video: &str) -> Result<()> {
        let short = |text: &str| text.trim().chars().take(200).collect::<String>();
        let (title, artist) = (short(title), short(artist));
        if title.is_empty() || artist.is_empty() {
            bail!("a song needs a title and an artist");
        }
        if !link::is_id(video) {
            bail!("not a video: {video}");
        }
        let video = video.to_string();
        self.spawn(move |importer| {
            importer.run_song(&title, &artist, &video).with_context(|| format!("{title} was not saved"))
        })
    }

    fn spawn(&self, work: impl FnOnce(&Importer) -> Result<()> + Send + 'static) -> Result<()> {
        let mut status = self.status.lock().unwrap();
        if status.as_ref().is_some_and(|s| s.running) {
            bail!("an import is already running");
        }
        *status = Some(ImportStatus { running: true, ..Default::default() });
        drop(status);
        CANCELLED.store(false, SeqCst);

        let importer = self.clone();
        std::thread::spawn(move || {
            let outcome = work(&importer);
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

    fn run_song(&self, title: &str, artist: &str, video: &str) -> Result<()> {
        self.update(|s| (s.name, s.total) = (format!("{title} — {artist}"), 1));
        let folder = self.covered(music_dir()?.join("YouTube").join("Singles"))?;
        let file = download_as(video, &folder, title, artist);
        let _ = std::fs::remove_dir_all(folder.join(".partial"));
        let id = self.library.index(&file?)?;
        if let Some(track) = self.library.tracks_by_id(&[id])?.first() {
            self.library.save_setting(&song_setting(title, artist), &track.path);
        }
        self.update(|s| s.done = 1);
        Ok(())
    }

    /// Makes `folder` and has the library look in it.
    fn covered(&self, folder: PathBuf) -> Result<PathBuf> {
        std::fs::create_dir_all(&folder).with_context(|| format!("cannot create {}", folder.display()))?;
        let folder = folder.canonicalize()?;
        // Files outside every library folder would be dropped by the next scan.
        self.library.ensure_covered(&folder)?;
        Ok(folder)
    }

    fn update(&self, change: impl FnOnce(&mut ImportStatus)) {
        if let Some(status) = self.status.lock().unwrap().as_mut() {
            change(status);
        }
    }

    fn run(&self, link: &Link) -> Result<()> {
        let job = Job::read(link)?;
        let root = music_dir()?.join(job.source);
        let name = Some(link::folder_name(&job.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Playlist".into());
        let name = if job.list.is_some() { name } else { "Singles".into() };
        let folder = match job.list.as_ref().and_then(|id| self.library.setting(&format!("import-folder:{id}"))) {
            Some(known) => PathBuf::from(known),
            None => root.join(name),
        };
        let folder = self.covered(folder)?;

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
