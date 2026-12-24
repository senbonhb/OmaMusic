//! Strawberry's database, which is only ever read.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, Row};

use super::{Found, Song, location};

/// Columns: url, title, artist, rating (0 to 1, or -1), play count.
fn song(row: &Row, folder: &Path) -> rusqlite::Result<Song> {
    let text = |at| row.get::<_, Option<String>>(at).map(|text| text.filter(|text| !text.is_empty()));
    let rating: Option<f64> = row.get(3)?;
    Ok(Song {
        path: text(0)?.and_then(|at| location(&at, folder)),
        title: text(1)?,
        artist: text(2)?,
        stars: rating.map(|r| (r * 5.0).round() as i64).filter(|s| (1..=5).contains(s)).map(|s| s as u8),
        plays: row.get::<_, Option<i64>>(4)?.map_or(0, |n| u32::try_from(n).unwrap_or(0)),
    })
}

pub(super) fn read(path: &Path) -> Result<Found> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let folder = path.parent().unwrap_or(Path::new("/"));
    let mut found = Found::default();
    let mut places = HashMap::new();

    let mut songs = db
        .prepare("SELECT CAST(url AS TEXT), title, artist, rating, playcount, ROWID FROM songs")
        .context("not a Strawberry database")?;
    let mut rows = songs.query([])?;
    while let Some(row) = rows.next()? {
        places.insert(row.get::<_, i64>(5)?, found.songs.len());
        found.songs.push(song(row, folder)?);
    }

    let mut items = db.prepare(
        "SELECT CAST(i.url AS TEXT), i.title, i.artist, i.rating, i.playcount, i.collection_id, p.name, p.ROWID
         FROM playlist_items i JOIN playlists p ON p.ROWID = i.playlist ORDER BY p.ROWID, i.ROWID",
    )?;
    let mut rows = items.query([])?;
    let mut last = None;
    while let Some(row) = rows.next()? {
        // A song from the collection is listed by its id, any other with its own details.
        let known = row.get::<_, Option<i64>>(5)?.and_then(|id| places.get(&id).copied());
        let place = match known {
            Some(place) => place,
            None => {
                found.songs.push(song(row, folder)?);
                found.songs.len() - 1
            }
        };
        let list: i64 = row.get(7)?;
        if last != Some(list) {
            last = Some(list);
            found.playlists.push((row.get(6)?, Vec::new()));
        }
        if let Some((_, entries)) = found.playlists.last_mut() {
            entries.push(place);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_songs_ratings_and_playlists() {
        let path = std::env::temp_dir().join(format!("omamusic-strawberry-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE songs (title TEXT, artist TEXT, url TEXT, playcount INTEGER, rating INTEGER);
                 CREATE TABLE playlists (name TEXT);
                 CREATE TABLE playlist_items (playlist INTEGER, collection_id INTEGER, title TEXT, artist TEXT,
                     url TEXT, playcount INTEGER, rating INTEGER);
                 INSERT INTO songs VALUES ('One', 'Band', CAST('file:///m/a%20b.flac' AS BLOB), 4, 0.8);
                 INSERT INTO playlists VALUES ('Mine');
                 INSERT INTO playlist_items VALUES (1, 1, NULL, NULL, NULL, 0, -1);
                 INSERT INTO playlist_items VALUES (1, -1, 'Two', NULL, 'file:///m/c.mp3', 0, -1);",
            )
            .unwrap();
        let found = read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(found.playlists, [("Mine".to_string(), vec![0, 1])]);
        assert_eq!((found.songs[0].path.clone(), found.songs[0].stars), (Some("/m/a b.flac".into()), Some(4)));
        assert_eq!((found.songs[0].plays, found.songs[1].title.as_deref()), (4, Some("Two")));
    }
}
