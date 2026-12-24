//! Folder walking: keeps the database in line with what is on disk.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::Result;
use omamusic_protocol::{QualityTag, Track};
use rusqlite::params;

use super::Library;
use super::metadata::folder_cover_path;
use crate::audio::probe::is_allowed;

impl Library {
    /// Brings the database in line with the folders; unchanged files are only stat'ed.
    pub(super) fn scan(&self) -> Result<()> {
        // Read before walking, so a file indexed during the walk is not taken for a deleted one.
        let known: HashMap<String, (String, Option<String>)> = {
            let db = self.0.db.lock().unwrap();
            let mut query = db.prepare("SELECT path, stamp, art_path FROM tracks")?;
            let rows = query.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };

        let folders = self.folders()?;
        let mut files = Vec::new();
        let mut unreadable = Vec::new();
        let mut visited = HashSet::new();
        for folder in &folders {
            let folder = Path::new(folder);
            // An unmounted drive leaves its mount point behind, empty. A music folder with
            // nothing at all in it is taken for that, and nothing under it is forgotten.
            if std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none()) {
                unreadable.push(folder.to_path_buf());
            } else {
                walk(folder, &mut visited, &mut files, &mut unreadable);
            }
        }

        let mut present = HashSet::new();
        // A cover added or changed beside the music counts as a change too.
        let mut covers: HashMap<PathBuf, String> = HashMap::new();
        for path in files {
            let Some(text) = path.to_str() else {
                eprintln!("skipping {}: its name is not valid UTF-8", path.display());
                continue;
            };
            let Some(audio) = stamp(&path) else { continue };
            let cover =
                covers.entry(path.parent().unwrap_or(&path).to_path_buf()).or_insert_with(|| cover_stamp(&path));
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
            // An unmounted drive or unreadable folder must not wipe playlists.
            if !unreadable.iter().any(|f| Path::new(path).starts_with(f)) {
                db.execute("DELETE FROM tracks WHERE path = ?1", [path])?;
                self.bump();
            }
        }
        Ok(())
    }

    pub(super) fn upsert(&self, t: &Track, stamp: &str) -> Result<()> {
        let tag = if t.quality_tag == QualityTag::Lossless { "LOSSLESS" } else { "COMPRESSED" };
        self.0.db.lock().unwrap().execute(
            "INSERT INTO tracks (path, stamp, title, artist, album, album_artist, track_no, disc_no,
                year, duration_ms, sample_rate, bit_depth, codec, quality_tag, has_video, art_path, genre)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
             ON CONFLICT(path) DO UPDATE SET stamp=?2, title=?3, artist=?4, album=?5,
                album_artist=?6, track_no=?7, disc_no=?8, year=?9, duration_ms=?10,
                sample_rate=?11, bit_depth=?12, codec=?13, quality_tag=?14, has_video=?15,
                art_path=?16, genre=?17",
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
                t.art_path,
                t.genre
            ],
        )?;
        Ok(())
    }
}

/// Collects playable files, noting every directory that cannot be read.
fn walk(dir: &Path, visited: &mut HashSet<PathBuf>, files: &mut Vec<PathBuf>, unreadable: &mut Vec<PathBuf>) {
    let Ok(real) = dir.canonicalize() else { return unreadable.push(dir.to_path_buf()) };
    // What is shared is a copy of songs that are already listed.
    if crate::discover::share_dir().is_ok_and(|shared| shared == dir) {
        return;
    }
    // Guards against symlink loops and overlapping folders.
    if !visited.insert(real) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return unreadable.push(dir.to_path_buf()) };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(&path, visited, files, unreadable);
        } else if is_allowed(&path) {
            files.push(path);
        }
    }
}

/// Changes when the file does.
fn stamp(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}:{}", modified.as_nanos(), meta.len()))
}

fn cover_stamp(track: &Path) -> String {
    folder_cover_path(track).and_then(|c| stamp(&c)).unwrap_or_default()
}

/// Changes when the file or the cover beside it does.
pub(super) fn file_stamp(path: &Path) -> Option<String> {
    Some(format!("{}|{}", stamp(path)?, cover_stamp(path)))
}
