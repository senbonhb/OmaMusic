//! SQLite library, tag and cover-art extraction, folder scanning and watching.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use lofty::file::TaggedFileExt;
use lofty::tag::{Accessor, ItemKey};
use notify_debouncer_full::notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, new_debouncer};
use omamusic_protocol::{Library as Data, Playlist, QualityTag, Track};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::probe::{is_allowed, probe};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS folders (path TEXT PRIMARY KEY);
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

    /// Saved volume and bit-perfect choice.
    pub fn settings(&self) -> (f32, bool) {
        let db = self.0.db.lock().unwrap();
        let get = |key: &str| {
            db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get::<_, String>(0)).ok()
        };
        let volume = get("volume").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
        (volume.map_or(1.0, |v| v.clamp(0.0, 1.0)), get("bit_perfect").is_some_and(|v| v == "true"))
    }

    pub fn save_settings(&self, volume: f32, bit_perfect: bool) {
        let db = self.0.db.lock().unwrap();
        for (key, value) in [("volume", volume.to_string()), ("bit_perfect", bit_perfect.to_string())] {
            if let Err(e) = db.execute("INSERT OR REPLACE INTO settings VALUES (?1, ?2)", [key, &value]) {
                eprintln!("cannot save {key}: {e}");
            }
        }
    }

    /// Whether to show the playing song on Discord; on unless switched off.
    pub fn discord(&self) -> bool {
        let db = self.0.db.lock().unwrap();
        db.query_row("SELECT value FROM settings WHERE key = 'discord'", [], |r| r.get::<_, String>(0))
            .map_or(true, |v| v != "false")
    }

    pub fn save_discord(&self, enabled: bool) {
        let db = self.0.db.lock().unwrap();
        let value = enabled.to_string();
        if let Err(e) = db.execute("INSERT OR REPLACE INTO settings VALUES ('discord', ?1)", [value]) {
            eprintln!("cannot save discord: {e}");
        }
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

    /// Brings the database in line with the folders; unchanged files are only stat'ed.
    fn scan(&self) -> Result<()> {
        let folders = self.folders()?;
        let mut files = Vec::new();
        let mut unreadable = Vec::new();
        let mut visited = HashSet::new();
        for folder in &folders {
            if !walk(Path::new(folder), &mut visited, &mut files) {
                unreadable.push(PathBuf::from(folder));
            }
        }

        let known: HashMap<String, (String, Option<String>)> = {
            let db = self.0.db.lock().unwrap();
            let mut query = db.prepare("SELECT path, stamp, art_path FROM tracks")?;
            let rows = query.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };

        let mut present = HashSet::new();
        // A cover added or changed beside the music counts as a change too.
        let mut covers: HashMap<PathBuf, String> = HashMap::new();
        for path in files {
            let Some(text) = path.to_str() else { continue };
            let Some(audio) = stamp(&path) else { continue };
            let cover = covers
                .entry(path.parent().unwrap_or(&path).to_path_buf())
                .or_insert_with(|| folder_cover_path(&path).and_then(|c| stamp(&c)).unwrap_or_default());
            let stamp = format!("{audio}|{cover}");
            let unchanged = known
                .get(text)
                .is_some_and(|(old, art)| *old == stamp && art.as_ref().is_none_or(|a| Path::new(a).is_file()));
            if unchanged {
                present.insert(text.to_string());
                continue;
            }
            match self.read_track(&path) {
                Ok(track) => {
                    self.upsert(&track, &stamp)?;
                    present.insert(text.to_string());
                    self.bump();
                }
                Err(e) => eprintln!("skipping {text}: {e:#}"),
            }
        }

        let db = self.0.db.lock().unwrap();
        for path in known.keys().filter(|p| !present.contains(*p)) {
            // An unmounted drive must not wipe playlists.
            if !unreadable.iter().any(|f| Path::new(path).starts_with(f)) {
                db.execute("DELETE FROM tracks WHERE path = ?1", [path])?;
                self.bump();
            }
        }
        Ok(())
    }

    fn upsert(&self, t: &Track, stamp: &str) -> Result<()> {
        let tag = if t.quality_tag == QualityTag::Lossless { "LOSSLESS" } else { "COMPRESSED" };
        self.0.db.lock().unwrap().execute(
            "INSERT INTO tracks (path, stamp, title, artist, album, album_artist, track_no, disc_no,
                year, duration_ms, sample_rate, bit_depth, codec, quality_tag, has_video, art_path)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
             ON CONFLICT(path) DO UPDATE SET stamp=?2, title=?3, artist=?4, album=?5,
                album_artist=?6, track_no=?7, disc_no=?8, year=?9, duration_ms=?10,
                sample_rate=?11, bit_depth=?12, codec=?13, quality_tag=?14, has_video=?15,
                art_path=?16",
            params![
                t.path,
                stamp,
                t.title,
                t.artist,
                t.album,
                t.album_artist,
                t.track_no,
                t.disc_no,
                t.year,
                t.duration_ms.map(|v| v as i64),
                t.sample_rate,
                t.bit_depth,
                t.codec,
                tag,
                t.has_video,
                t.art_path
            ],
        )?;
        Ok(())
    }

    /// Probes the stream, then adds tags and cover art.
    fn read_track(&self, path: &Path) -> Result<Track> {
        let mut track = probe(path)?;
        match lofty::read_from_path(path) {
            Ok(file) => {
                if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
                    let text = |v: Option<std::borrow::Cow<'_, str>>| {
                        v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
                    };
                    if let Some(title) = text(tag.title()) {
                        track.title = title;
                    }
                    track.artist = text(tag.artist());
                    track.album = text(tag.album());
                    track.album_artist = text(tag.get_string(ItemKey::AlbumArtist).map(Into::into));
                    track.track_no = tag.track();
                    track.disc_no = tag.disk();
                    track.year = [ItemKey::RecordingDate, ItemKey::Year]
                        .into_iter()
                        .find_map(|k| tag.get_string(k)?.get(..4)?.parse().ok());
                    if let Some(picture) = tag.pictures().first() {
                        track.art_path = self.cache_art(picture.data());
                    }
                }
            }
            Err(e) => eprintln!("no tags in {}: {e}", path.display()),
        }
        if track.art_path.is_none() {
            if track.has_video {
                track.art_path = self.poster(path);
            } else if let Some(data) = folder_cover(path) {
                track.art_path = self.cache_art(&data);
            }
        }
        Ok(track)
    }

    /// Stores an image under its content hash and returns the file path.
    fn cache_art(&self, data: &[u8]) -> Option<String> {
        let extension = match data {
            [0xff, 0xd8, ..] => "jpg",
            [0x89, b'P', b'N', b'G', ..] => "png",
            _ => return None,
        };
        let file = self.0.art_dir.join(format!("{:016x}.{extension}", fnv1a(data)));
        if !file.exists() {
            std::fs::write(&file, data).ok()?;
        }
        file.to_str().map(String::from)
    }

    /// First video frame, if `ffmpeg` is installed.
    fn poster(&self, path: &Path) -> Option<String> {
        let out = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-protocol_whitelist", "file", "-i"])
            .arg(path)
            .args(["-map", "0:v:0", "-frames:v", "1", "-vf", "scale='min(640,iw)':-2"])
            .args(["-f", "image2pipe", "-c:v", "mjpeg", "-"])
            .output()
            .ok()?;
        self.cache_art(&out.stdout)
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

    pub fn create_playlist(&self, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a playlist needs a name");
        }
        self.0
            .db
            .lock()
            .unwrap()
            .execute("INSERT INTO playlists (name) VALUES (?1)", [name])
            .context("a playlist with that name already exists")?;
        self.bump();
        Ok(())
    }

    pub fn delete_playlist(&self, id: u64) -> Result<()> {
        self.0.db.lock().unwrap().execute("DELETE FROM playlists WHERE id = ?1", [id as i64])?;
        self.bump();
        Ok(())
    }

    pub fn set_playlist(&self, id: u64, track_ids: &[u64]) -> Result<()> {
        let mut db = self.0.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", [id as i64])?;
        for (position, &track) in track_ids.iter().enumerate() {
            tx.execute(
                "INSERT INTO playlist_tracks VALUES (?1, ?2, ?3)",
                params![id as i64, position as i64, track as i64],
            )
            .context("unknown playlist or track")?;
        }
        tx.commit()?;
        drop(db);
        self.bump();
        Ok(())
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

/// Collects playable files. Returns false if `dir` itself cannot be read.
fn walk(dir: &Path, visited: &mut HashSet<PathBuf>, files: &mut Vec<PathBuf>) -> bool {
    let Ok(real) = dir.canonicalize() else { return false };
    // Guards against symlink loops and overlapping folders.
    if !visited.insert(real) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(&path, visited, files);
        } else if is_allowed(&path) {
            files.push(path);
        }
    }
    true
}

/// Changes when the file does.
fn stamp(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}:{}", modified.as_nanos(), meta.len()))
}

/// `cover.jpg` and friends, for albums without embedded art.
fn folder_cover_path(track: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(track.parent()?).ok()?;
    entries.flatten().map(|e| e.path()).find(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        ["cover", "folder", "front"]
            .iter()
            .any(|stem| ["jpg", "jpeg", "png"].iter().any(|ext| name == format!("{stem}.{ext}")))
    })
}

fn folder_cover(track: &Path) -> Option<Vec<u8>> {
    let image = folder_cover_path(track)?;
    let meta = std::fs::metadata(&image).ok()?;
    (meta.is_file() && meta.len() < 20 << 20).then(|| std::fs::read(image).ok())?
}

/// Stable across runs, unlike the standard hasher.
fn fnv1a(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}
