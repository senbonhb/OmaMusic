//! SQLite library of the music found in the chosen folders.

mod import;
mod metadata;
mod playlists;
mod scan;
mod settings;
mod tracks;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use notify_debouncer_full::notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, new_debouncer};
use rusqlite::Connection;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS folders (path TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS lyrics (song TEXT PRIMARY KEY, reply TEXT NOT NULL, saved INTEGER NOT NULL DEFAULT (unixepoch()));
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL UNIQUE,
    stamp TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT, album TEXT, album_artist TEXT,
    track_no INTEGER, disc_no INTEGER, year INTEGER,
    duration_ms INTEGER,
    sample_rate INTEGER NOT NULL,
    bit_depth INTEGER,
    codec TEXT NOT NULL,
    quality_tag TEXT NOT NULL,
    has_video INTEGER NOT NULL,
    art_path TEXT
);
CREATE TABLE IF NOT EXISTS playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE);
CREATE TABLE IF NOT EXISTS playlist_tracks (
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY (playlist_id, position)
);";

enum Job {
    Scan,
    Watch(PathBuf),
    Unwatch(PathBuf),
}

struct Inner {
    db: Mutex<Connection>,
    art_dir: PathBuf,
    revision: AtomicU64,
    scanning: AtomicBool,
    jobs: Sender<Job>,
}

#[derive(Clone)]
pub struct Library(Arc<Inner>);

/// The listener's music folder; each download source keeps its own folder inside.
pub(crate) fn music_dir() -> Result<PathBuf> {
    std::env::var_os("OMAMUSIC_MUSIC_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Music")))
        .context("HOME is not set")
}

/// `$OMAMUSIC_HOME/<kind>` for tests, else the XDG directory.
fn app_dir(kind: &str, xdg: &str, fallback: &str) -> Result<PathBuf> {
    if let Some(home) = std::env::var_os("OMAMUSIC_HOME") {
        return Ok(PathBuf::from(home).join(kind));
    }
    let base = std::env::var_os(xdg)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
        .context("HOME is not set")?;
    Ok(base.join("omamusic"))
}

impl Library {
    pub fn open() -> Result<Self> {
        let data = app_dir("data", "XDG_DATA_HOME", ".local/share")?;
        let art_dir = app_dir("cache", "XDG_CACHE_HOME", ".cache")?.join("art");
        std::fs::create_dir_all(&data)?;
        std::fs::create_dir_all(&art_dir)?;

        let file = data.join("library.db");
        let first_run = !file.exists();
        let db = Connection::open(&file)?;
        db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        db.execute_batch(SCHEMA)?;
        if first_run && let Some(music) = music_dir().ok().filter(|m| m.is_dir()) {
            db.execute("INSERT INTO folders VALUES (?1)", [music.to_string_lossy()])?;
        }

        let (jobs, queue) = channel::<Job>();
        let library = Library(Arc::new(Inner {
            db: Mutex::new(db),
            art_dir,
            revision: AtomicU64::new(1),
            scanning: AtomicBool::new(true),
            jobs: jobs.clone(),
        }));

        let worker = library.clone();
        let changed = jobs.clone();
        let mut watcher = new_debouncer(Duration::from_secs(1), None, move |events: DebounceEventResult| {
            if events.is_ok() {
                let _ = changed.send(Job::Scan);
            }
        })?;
        for folder in library.folders()? {
            if let Err(e) = watcher.watch(&folder, RecursiveMode::Recursive) {
                eprintln!("cannot watch {folder}: {e}");
            }
        }
        std::thread::Builder::new().name("library".into()).spawn(move || {
            while let Ok(first) = queue.recv() {
                let mut scan = false;
                // Coalesce whatever piled up into one scan.
                for job in std::iter::once(first).chain(queue.try_iter()) {
                    match job {
                        Job::Scan => scan = true,
                        Job::Watch(path) => {
                            if let Err(e) = watcher.watch(&path, RecursiveMode::Recursive) {
                                eprintln!("cannot watch {}: {e}", path.display());
                            }
                            scan = true;
                        }
                        Job::Unwatch(path) => {
                            let _ = watcher.unwatch(&path);
                            scan = true;
                        }
                    }
                }
                if scan {
                    worker.0.scanning.store(true, Relaxed);
                    if let Err(e) = worker.scan() {
                        eprintln!("scan failed: {e:#}");
                    }
                    worker.0.scanning.store(false, Relaxed);
                }
            }
        })?;
        let _ = jobs.send(Job::Scan);
        Ok(library)
    }

    pub fn revision(&self) -> u64 {
        self.0.revision.load(Relaxed)
    }

    pub fn scanning(&self) -> bool {
        self.0.scanning.load(Relaxed)
    }

    fn bump(&self) {
        self.0.revision.fetch_add(1, Relaxed);
    }

    pub fn rescan(&self) {
        let _ = self.0.jobs.send(Job::Scan);
    }

    fn folders(&self) -> Result<Vec<String>> {
        let db = self.0.db.lock().unwrap();
        let mut query = db.prepare("SELECT path FROM folders ORDER BY path")?;
        let rows = query.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_folder(&self, path: &Path) -> Result<()> {
        if !path.is_absolute() || !path.is_dir() {
            bail!("not a folder: {}", path.display());
        }
        let path = path.canonicalize()?;
        let text = path.to_str().context("folder name is not valid UTF-8")?;
        self.0.db.lock().unwrap().execute("INSERT OR IGNORE INTO folders VALUES (?1)", [text])?;
        self.bump();
        let _ = self.0.jobs.send(Job::Watch(path));
        Ok(())
    }

    pub fn remove_folder(&self, path: &str) -> Result<()> {
        self.0.db.lock().unwrap().execute("DELETE FROM folders WHERE path = ?1", [path])?;
        self.bump();
        let _ = self.0.jobs.send(Job::Unwatch(path.into()));
        Ok(())
    }
}
