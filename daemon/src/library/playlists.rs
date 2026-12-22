//! Named, ordered lists of library tracks.

use anyhow::{Context, Result, bail};
use rusqlite::params;

use super::Library;

impl Library {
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
