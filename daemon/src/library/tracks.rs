//! Reading tracks and playlists back out of the database.

use std::path::Path;

use anyhow::Result;
use omamusic_protocol::{Library as Data, Playlist, QualityTag, Track};
use rusqlite::{OptionalExtension, Row};

use super::Library;

const COLUMNS: &str = "id, path, title, artist, album, album_artist, track_no, disc_no, year, \
    duration_ms, sample_rate, bit_depth, codec, quality_tag, has_video, \
    coalesce(art_path, (SELECT s.art_path FROM tracks s WHERE s.album = tracks.album \
        AND coalesce(s.album_artist, s.artist) IS coalesce(tracks.album_artist, tracks.artist) \
        AND s.art_path IS NOT NULL AND s.has_video = 0 ORDER BY s.path LIMIT 1)), genre, (SELECT stars FROM ratings r WHERE r.path = tracks.path)";

impl Library {
    /// The entry for `path` in the library, whether or not the file can be reached right now.
    pub fn indexed(&self, path: &Path) -> Result<Option<Track>> {
        Ok(self
            .0
            .db
            .lock()
            .unwrap()
            .query_row(&format!("SELECT {COLUMNS} FROM tracks WHERE path = ?1"), [path.to_string_lossy()], row_to_track)
            .optional()?)
    }

    /// The indexed entry for `path`, or a freshly read one for files outside the library.
    pub fn track_for(&self, path: &Path) -> Result<Track> {
        match self.indexed(path)? {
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
        genre: r.get(16)?,
        rating: r.get(17)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the index every coverless track scans the whole table, which takes
    /// seconds in a large library.
    #[test]
    fn borrowing_album_art_does_not_scan_the_library() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(super::super::SCHEMA).unwrap();
        let mut query = db.prepare(&format!("EXPLAIN QUERY PLAN SELECT {COLUMNS} FROM tracks WHERE id = 1")).unwrap();
        let plan: Vec<String> = query.query_map([], |r| r.get(3)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert!(plan.iter().any(|step| step.contains("tracks_album_art")), "{plan:?}");
    }
}
