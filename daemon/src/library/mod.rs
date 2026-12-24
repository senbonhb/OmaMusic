//! SQLite library of the music found in the chosen folders.

mod history;
mod import;
mod metadata;
mod playlists;
mod quality;
mod scan;
mod settings;
mod tracks;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use notify_debouncer_full::notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, new_debouncer};
use rusqlite::Connection;

use crate::paths::{Kind, app_dir, music_dir};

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
    art_path TEXT,
    genre TEXT
);
-- Tracks without their own cover borrow one from the album; see `tracks::COLUMNS`.
CREATE INDEX IF NOT EXISTS tracks_album_art ON tracks(album, path) WHERE art_path IS NOT NULL AND has_video = 0;
CREATE TABLE IF NOT EXISTS playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE);
CREATE TABLE IF NOT EXISTS playlist_tracks (
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY (playlist_id, position)
);
-- Not tied to `tracks`: a song moved or removed keeps what it was played.
CREATE TABLE IF NOT EXISTS plays (
    at INTEGER NOT NULL DEFAULT (unixepoch()),
    path TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT
);
CREATE INDEX IF NOT EXISTS plays_at ON plays(at);
CREATE INDEX IF NOT EXISTS plays_path ON plays(path);
-- By path, so a rescan or an upgrade keeps them.
CREATE TABLE IF NOT EXISTS ratings (path TEXT PRIMARY KEY, stars INTEGER NOT NULL);
-- Each for the version of the file that `stamp` names.
CREATE TABLE IF NOT EXISTS quality (path TEXT PRIMARY KEY, stamp TEXT NOT NULL, report TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS loudness (path TEXT PRIMARY KEY, stamp TEXT NOT NULL, lufs REAL, peak REAL);";

/// Brings a database from an earlier version up to `SCHEMA`.
fn upgrade(db: &Connection) -> rusqlite::Result<()> {
    let has_genre = db.prepare("SELECT 1 FROM pragma_table_info('tracks') WHERE name = 'genre'")?.exists([])?;
    if !has_genre {
        // No stamp matches an empty one, so the next scan reads every file again.
        db.execute_batch("BEGIN; ALTER TABLE tracks ADD COLUMN genre TEXT; UPDATE tracks SET stamp = ''; COMMIT;")?;
    }
    Ok(())
}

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
    /// Songs about to play whose loudness is not known.
    wanted: Mutex<VecDeque<String>>,
}

#[derive(Clone)]
pub struct Library(Arc<Inner>);

impl Library {
    pub fn open() -> Result<Self> {
        let data = app_dir(Kind::Data)?;
        let art_dir = app_dir(Kind::Cache)?.join("art");
        std::fs::create_dir_all(&data)?;
        std::fs::create_dir_all(&art_dir)?;

        let file = data.join("library.db");
        let first_run = !file.exists();
        let db = Connection::open(&file)?;
        // A scan writes a row per song, and syncing the disk after each one takes minutes for a
        // large library. With WAL, `NORMAL` can lose the last writes to a power cut but cannot
        // corrupt the database.
        db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        db.execute_batch(SCHEMA)?;
        upgrade(&db)?;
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
            wanted: Mutex::default(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_library_gains_genres_and_is_read_again() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE tracks (path TEXT, stamp TEXT); INSERT INTO tracks VALUES ('a', '1:2');")
            .unwrap();
        for _ in 0..2 {
            upgrade(&db).unwrap();
        }
        let row: (String, Option<String>) =
            db.query_row("SELECT stamp, genre FROM tracks", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(row, (String::new(), None));
    }
}
