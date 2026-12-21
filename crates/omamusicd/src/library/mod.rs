//! SQLite library of the music found in the chosen folders.

mod import;
mod metadata;
mod playlists;
mod scan;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use notify_debouncer_full::notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, new_debouncer};
use omamusic_protocol::{Library as Data, Playlist, QualityTag, Track};
use rusqlite::{Connection, OptionalExtension, Row};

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

const COLUMNS: &str = "id, path, title, artist, album, album_artist, track_no, disc_no, year, \
    duration_ms, sample_rate, bit_depth, codec, quality_tag, has_video, \
    coalesce(art_path, (SELECT s.art_path FROM tracks s WHERE s.album = tracks.album \
        AND coalesce(s.album_artist, s.artist) IS coalesce(tracks.album_artist, tracks.artist) \
        AND s.art_path IS NOT NULL AND s.has_video = 0 ORDER BY s.path LIMIT 1))";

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
        if first_run {
            let music = std::env::var_os("OMAMUSIC_MUSIC_DIR")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Music")));
            if let Some(music) = music.filter(|m| m.is_dir()) {
                db.execute("INSERT INTO folders VALUES (?1)", [music.to_string_lossy()])?;
            }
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

    /// The indexed entry for `path`, or a freshly read one for files outside the library.
    pub fn track_for(&self, path: &Path) -> Result<Track> {
        let found = self
            .0
            .db
            .lock()
            .unwrap()
            .query_row(&format!("SELECT {COLUMNS} FROM tracks WHERE path = ?1"), [path.to_string_lossy()], row_to_track)
            .optional()?;
        match found {
            Some(track) if path.is_file() => Ok(track),
            _ => self.read_track(path),
        }
    }

    /// In the order asked for; unknown ids are dropped.
    pub fn tracks_by_id(&self, ids: &[u64]) -> Result<Vec<Track>> {
        let db = self.0.db.lock().unwrap();
        let mut query = db.prepare(&format!("SELECT {COLUMNS} FROM tracks WHERE id = ?1"))?;
        let mut tracks = Vec::with_capacity(ids.len());
        for &id in ids {
            tracks.extend(query.query_row([id as i64], row_to_track).optional()?);
        }
        Ok(tracks)
    }

    pub fn snapshot(&self) -> Result<Data> {
        let folders = self.folders()?;
        let db = self.0.db.lock().unwrap();
        let tracks = db
            .prepare(&format!(
                "SELECT {COLUMNS} FROM tracks ORDER BY coalesce(album_artist, artist) COLLATE NOCASE,
                 album COLLATE NOCASE, disc_no, track_no, title COLLATE NOCASE"
            ))?
            .query_map([], row_to_track)?
            .collect::<rusqlite::Result<_>>()?;
        let mut playlists: Vec<Playlist> = db
            .prepare("SELECT id, name FROM playlists ORDER BY name COLLATE NOCASE")?
            .query_map([], |r| Ok(Playlist { id: r.get::<_, i64>(0)? as u64, name: r.get(1)?, track_ids: vec![] }))?
            .collect::<rusqlite::Result<_>>()?;
        let mut entries =
            db.prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position")?;
        for playlist in &mut playlists {
            playlist.track_ids = entries
                .query_map([playlist.id as i64], |r| Ok(r.get::<_, i64>(0)? as u64))?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(Data { folders, tracks, playlists })
    }
}

fn row_to_track(r: &Row) -> rusqlite::Result<Track> {
    let tag: String = r.get(13)?;
    Ok(Track {
        id: r.get::<_, i64>(0)? as u64,
        path: r.get(1)?,
        title: r.get(2)?,
        artist: r.get(3)?,
        album: r.get(4)?,
        album_artist: r.get(5)?,
        track_no: r.get(6)?,
        disc_no: r.get(7)?,
        year: r.get(8)?,
        duration_ms: r.get::<_, Option<i64>>(9)?.map(|v| v as u64),
        sample_rate: r.get(10)?,
        bit_depth: r.get(11)?,
        codec: r.get(12)?,
        quality_tag: if tag == "LOSSLESS" { QualityTag::Lossless } else { QualityTag::Compressed },
        has_video: r.get(14)?,
        art_path: r.get(15)?,
        video_url: None,
    })
}
