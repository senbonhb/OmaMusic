//! What has been played.

use anyhow::{Result, bail};
use omamusic_protocol::{Played, Track};
use rusqlite::params;

use super::Library;

impl Library {
    pub fn record_play(&self, track: &Track) {
        let db = self.0.db.lock().unwrap();
        let sql = "INSERT INTO plays (path, title, artist) VALUES (?1, ?2, ?3)";
        if let Err(e) = db.execute(sql, params![track.path, track.title, track.artist]) {
            eprintln!("cannot save the play history: {e}");
        }
    }

    pub fn set_rating(&self, id: u64, stars: u8) -> Result<()> {
        if stars > 5 {
            bail!("a rating is 1 to 5 stars");
        }
        let db = self.0.db.lock().unwrap();
        if stars == 0 {
            db.execute("DELETE FROM ratings WHERE path = (SELECT path FROM tracks WHERE id = ?1)", [id as i64])?;
        } else {
            let sql = "INSERT OR REPLACE INTO ratings SELECT path, ?2 FROM tracks WHERE id = ?1";
            db.execute(sql, params![id as i64, stars])?;
        }
        drop(db);
        self.bump();
        Ok(())
    }

    /// Ratings and play counts from another player. A rating given here is kept. Counts carry
    /// no dates, so they show under "All time" only, and importing again does not add to them.
    pub fn bring_over(&self, songs: &[(&Track, Option<u8>, u32)]) -> Result<()> {
        let mut db = self.0.db.lock().unwrap();
        let tx = db.transaction()?;
        for &(track, stars, plays) in songs {
            if let Some(stars) = stars {
                tx.execute("INSERT OR IGNORE INTO ratings VALUES (?1, ?2)", params![track.path, stars])?;
            }
            if plays > 0 {
                tx.execute("DELETE FROM plays WHERE path = ?1 AND at = 0", [&track.path])?;
                let mut add =
                    tx.prepare_cached("INSERT INTO plays (at, path, title, artist) VALUES (0, ?1, ?2, ?3)")?;
                // Nobody has played a song ten thousand times; a damaged file might say so.
                for _ in 0..plays.min(10_000) {
                    add.execute(params![track.path, track.title, track.artist])?;
                }
            }
        }
        tx.commit()?;
        drop(db);
        self.bump();
        Ok(())
    }

    /// Each song played in the last `days`, or ever without it, the most played first.
    pub fn listening(&self, days: Option<u32>) -> Result<Vec<Played>> {
        let db = self.0.db.lock().unwrap();
        // With one `max`, SQLite takes the other columns from the row that has it.
        let mut query = db.prepare(
            "SELECT path, title, artist, count(*) AS plays, max(rowid) AS latest FROM plays
             WHERE ?1 IS NULL OR at > unixepoch() - ?1 * 86400
             GROUP BY lower(title), lower(coalesce(artist, ''))
             ORDER BY plays DESC, latest DESC",
        )?;
        let rows = query.query_map([days], |r| {
            Ok(Played { path: r.get(0)?, title: r.get(1)?, artist: r.get(2)?, plays: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
