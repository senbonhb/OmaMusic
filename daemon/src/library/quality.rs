//! Kept results of quality checks and loudness measurements. Both hold for one version of a
//! file: the track's stamp changes with the file.

use anyhow::Result;
use omamusic_protocol::{Checked, QualityReport, Track};
use rusqlite::{OptionalExtension, params};

use super::Library;

impl Library {
    pub fn save_quality(&self, path: &str, report: &QualityReport) -> Result<()> {
        let json = serde_json::to_string(report)?;
        let db = self.0.db.lock().unwrap();
        db.execute(
            "INSERT OR REPLACE INTO quality SELECT path, stamp, ?2 FROM tracks WHERE path = ?1",
            params![path, json],
        )?;
        Ok(())
    }

    pub fn quality_results(&self) -> Result<Vec<Checked>> {
        let db = self.0.db.lock().unwrap();
        let mut query =
            db.prepare("SELECT t.id, q.report FROM quality q JOIN tracks t ON t.path = q.path AND t.stamp = q.stamp")?;
        let rows = query.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut results = Vec::new();
        for row in rows {
            let (id, json) = row?;
            if let Ok(report) = serde_json::from_str::<QualityReport>(&json)
                && report.method == crate::quality::METHOD
            {
                results.push(Checked { track_id: id as u64, report });
            }
        }
        Ok(results)
    }

    pub fn levelling(&self) -> bool {
        self.setting("levelling").is_some_and(|v| v == "true")
    }

    /// Asks for a song to be measured before the rest.
    pub fn want_loudness(&self, path: &str) {
        let mut wanted = self.0.wanted.lock().unwrap();
        if !wanted.iter().any(|w| w == path) {
            wanted.push_back(path.into());
        }
    }

    pub fn take_wanted(&self) -> Option<String> {
        self.0.wanted.lock().unwrap().pop_front()
    }

    /// Whether this version of the file has been looked at.
    pub fn measured(&self, path: &str) -> bool {
        let db = self.0.db.lock().unwrap();
        let sql = "SELECT 1 FROM loudness l JOIN tracks t ON t.path = l.path AND t.stamp = l.stamp WHERE l.path = ?1";
        db.query_row(sql, [path], |_| Ok(())).optional().ok().flatten().is_some()
    }

    /// `None` records that there is nothing to measure.
    pub fn save_loudness(&self, path: &str, loudness: Option<(f64, f64)>) {
        let db = self.0.db.lock().unwrap();
        let sql = "INSERT OR REPLACE INTO loudness SELECT path, stamp, ?2, ?3 FROM tracks WHERE path = ?1";
        if let Err(e) = db.execute(sql, params![path, loudness.map(|l| l.0), loudness.map(|l| l.1)]) {
            eprintln!("cannot save the loudness of {path}: {e}");
        }
    }

    /// LUFS and peak.
    pub fn loudness(&self, path: &str) -> Option<(f64, f64)> {
        let db = self.0.db.lock().unwrap();
        let sql = "SELECT l.lufs, l.peak FROM loudness l JOIN tracks t ON t.path = l.path AND t.stamp = l.stamp
                   WHERE l.path = ?1 AND l.lufs IS NOT NULL";
        db.query_row(sql, [path], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten()
    }

    /// The loudness of the album `track` is on, once every song of it has been measured.
    pub fn album_loudness(&self, track: &Track) -> Option<(f64, f64)> {
        let album = track.album.as_deref()?;
        let filed = track.album_artist.as_deref().or(track.artist.as_deref());
        let db = self.0.db.lock().unwrap();
        let mut query = db
            .prepare(
                "SELECT l.lufs, l.peak, coalesce(t.duration_ms, 0) FROM tracks t
                 LEFT JOIN loudness l ON l.path = t.path AND l.stamp = t.stamp
                 WHERE t.album = ?1 AND coalesce(t.album_artist, t.artist) IS ?2",
            )
            .ok()?;
        let mut rows = query.query(params![album, filed]).ok()?;
        let (mut energy, mut time, mut peak) = (0.0, 0.0, 0.0f64);
        while let Some(row) = rows.next().ok()? {
            let lufs: f64 = row.get::<_, Option<f64>>(0).ok()??;
            let length = row.get::<_, i64>(2).ok()? as f64;
            energy += length * 10f64.powf(lufs / 10.0);
            time += length;
            peak = peak.max(row.get::<_, Option<f64>>(1).ok()??);
        }
        (time > 0.0).then(|| (10.0 * (energy / time).log10(), peak))
    }

    /// Songs whose loudness has not been looked at.
    pub fn unmeasured(&self) -> Result<Vec<String>> {
        let db = self.0.db.lock().unwrap();
        let mut query = db.prepare(
            "SELECT t.path FROM tracks t LEFT JOIN loudness l ON l.path = t.path AND l.stamp = t.stamp
             WHERE l.path IS NULL AND t.codec != 'no audio'",
        )?;
        let rows = query.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
