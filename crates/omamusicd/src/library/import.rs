//! What importing needs: indexing one file at once, and keeping a mirrored playlist.

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, params};

use super::Library;
use super::scan::file_stamp;

impl Library {
    /// Adds `folder` to the library unless a chosen folder already contains it.
    pub fn ensure_covered(&self, folder: &Path) -> Result<()> {
        let covered = self.folders()?.iter().any(|f| folder.starts_with(f));
        if covered { Ok(()) } else { self.add_folder(folder) }
    }

    /// Indexes one file now, without waiting for a scan, and returns its id.
    pub fn index(&self, path: &Path) -> Result<u64> {
        let track = self.read_track(path)?;
        let stamp = file_stamp(path).context("cannot read the file")?;
        self.upsert(&track, &stamp)?;
        self.bump();
        let db = self.0.db.lock().unwrap();
        let id = db.query_row("SELECT id FROM tracks WHERE path = ?1", [&track.path], |r| r.get::<_, i64>(0))?;
        Ok(id as u64)
    }

    /// The playlist that mirrors the YouTube list `source`, created on first use.
    pub fn imported_playlist(&self, source: &str, title: &str) -> Result<u64> {
        let key = format!("import-playlist:{source}");
        let db = self.0.db.lock().unwrap();
        let exists = |id: i64| db.query_row("SELECT 1 FROM playlists WHERE id = ?1", [id], |_| Ok(())).optional();
        let known = db
            .query_row("SELECT value FROM settings WHERE key = ?1", [&key], |r| r.get::<_, String>(0))
            .optional()?
            .and_then(|v| v.parse::<i64>().ok());
        if let Some(id) = known
            && exists(id)?.is_some()
        {
            return Ok(id as u64);
        }
        // Never take over a playlist that happens to have the same name.
        let title = Some(title.trim()).filter(|t| !t.is_empty()).unwrap_or("Imported");
        let mut name = title.to_string();
        let mut number = 1;
        while db.execute("INSERT OR IGNORE INTO playlists (name) VALUES (?1)", [&name])? == 0 {
            number += 1;
            name = format!("{title} ({number})");
        }
        let id = db.last_insert_rowid();
        db.execute("INSERT OR REPLACE INTO settings VALUES (?1, ?2)", params![key, id.to_string()])?;
        drop(db);
        self.bump();
        Ok(id as u64)
    }

    /// Puts `imported` first, in order, followed by the playlist's other entries.
    /// With `replacing`, other entries from that folder are left out.
    pub fn merge_playlist(&self, id: u64, imported: &[u64], replacing: Option<&Path>) -> Result<()> {
        let kept: Vec<u64> = {
            let db = self.0.db.lock().unwrap();
            let mut query = db.prepare(
                "SELECT t.id, t.path FROM playlist_tracks p JOIN tracks t ON t.id = p.track_id
                 WHERE p.playlist_id = ?1 ORDER BY p.position",
            )?;
            let rows = query.query_map([id as i64], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .filter(|(track, path)| {
                    !imported.contains(track) && !replacing.is_some_and(|folder| Path::new(path).starts_with(folder))
                })
                .map(|(track, _)| track)
                .collect()
        };
        self.set_playlist(id, &[imported, &kept].concat())
    }
}
