//! How the library is sorted into songs, albums and artists. Display only: playlists
//! keep their own entries, and nothing here changes a file or the database.

use std::collections::HashMap;

use omamusic_protocol::{QualityTag, Track};

/// Names that contain a comma and must not be read as two artists.
const WITH_COMMA: [&str; 6] = [
    "Tyler, The Creator",
    "Earth, Wind & Fire",
    "Crosby, Stills & Nash",
    "Crosby, Stills, Nash & Young",
    "Emerson, Lake & Palmer",
    "Blood, Sweat & Tears",
];
/// Two copies of one recording may differ by this much.
const SAME_LENGTH_MS: u64 = 2000;

fn fold(text: &str) -> String {
    text.trim().to_lowercase()
}

/// The first-named artist of "A, B".
pub fn primary_artist(names: &str) -> &str {
    let folded = fold(names);
    match WITH_COMMA.iter().find(|name| folded.starts_with(&fold(name))) {
        Some(known) => names.get(..known.len()).unwrap_or(names),
        None => names.split(", ").next().unwrap_or(names),
    }
}

fn song_key(track: &Track) -> (String, String) {
    (fold(&track.title), fold(primary_artist(track.artist.as_deref().unwrap_or_default())))
}

/// Whether two entries are copies of the same recording. Untagged files never are.
pub fn same_song(a: &Track, b: &Track) -> bool {
    if a.id == b.id && a.path == b.path {
        return true;
    }
    let tagged = |t: &Track| t.artist.as_ref().is_some_and(|artist| !artist.is_empty());
    match (a.duration_ms, b.duration_ms) {
        (Some(first), Some(second)) if tagged(a) && tagged(b) => {
            song_key(a) == song_key(b) && first.abs_diff(second) <= SAME_LENGTH_MS
        }
        _ => false,
    }
}

/// Higher is the better copy.
fn quality(track: &Track) -> (bool, u32, u32, bool) {
    let lossless = track.quality_tag == QualityTag::Lossless;
    (lossless, track.sample_rate, track.bit_depth.unwrap_or(0), track.art_path.is_some())
}

/// Each recording once, as its best copy, where its first copy stood.
pub fn unique_songs<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> Vec<Track> {
    let mut kept: Vec<Track> = Vec::new();
    let mut places: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for track in tracks {
        let at = places.entry(song_key(track)).or_default();
        match at.iter().find(|&&i| same_song(&kept[i], track)) {
            Some(&i) => {
                if quality(track) > quality(&kept[i]) {
                    kept[i] = track.clone();
                }
            }
            None => {
                at.push(kept.len());
                kept.push(track.clone());
            }
        }
    }
    kept
}

/// Whom an album or song is filed under.
pub fn filed_under(track: &Track) -> &str {
    primary_artist(track.album_artist.as_deref().or(track.artist.as_deref()).unwrap_or("Unknown artist"))
}

/// An album or an artist and its songs.
pub struct Group {
    pub key: String,
    pub name: String,
    pub artist: String,
    pub tracks: Vec<Track>,
}

/// Groups in the order their first tracks appear.
fn group_by<'a>(
    tracks: impl IntoIterator<Item = &'a Track>,
    key_of: impl Fn(&Track) -> String,
    name_of: impl Fn(&Track) -> String,
) -> Vec<Group> {
    let mut groups: Vec<(Group, Vec<&Track>)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for track in tracks {
        let key = key_of(track);
        let at = *places.entry(key.clone()).or_insert_with(|| {
            let group = Group { key, name: name_of(track), artist: filed_under(track).into(), tracks: Vec::new() };
            groups.push((group, Vec::new()));
            groups.len() - 1
        });
        groups[at].1.push(track);
    }
    groups.into_iter().map(|(group, members)| Group { tracks: unique_songs(members), ..group }).collect()
}

fn album_name(track: &Track) -> String {
    track.album.clone().unwrap_or_else(|| "Unknown album".into())
}

/// One entry per album title and first-named artist, in disc and track order.
pub fn albums<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> Vec<Group> {
    let key = |t: &Track| format!("{}\0{}", fold(filed_under(t)), fold(&album_name(t)));
    let mut groups = group_by(tracks, key, album_name);
    for group in &mut groups {
        group.tracks.sort_by_key(|t| (t.disc_no.unwrap_or(1), t.track_no.unwrap_or(0)));
    }
    groups.sort_by_cached_key(|group| (fold(&group.artist), fold(&group.name)));
    groups
}

/// One entry per first-named artist, however its capitals are written.
pub fn artists<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> Vec<Group> {
    let mut groups = group_by(tracks, |t| fold(filed_under(t)), |t| filed_under(t).into());
    groups.sort_by_cached_key(|group| fold(&group.name));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u64, title: &str, artist: Option<&str>) -> Track {
        Track {
            id,
            path: format!("/{id}"),
            title: title.into(),
            artist: artist.map(Into::into),
            album: None,
            album_artist: None,
            track_no: None,
            disc_no: None,
            year: None,
            duration_ms: Some(200_000),
            sample_rate: 44_100,
            bit_depth: None,
            codec: "mp3".into(),
            quality_tag: QualityTag::Compressed,
            has_video: false,
            art_path: None,
            video_url: None,
            genre: None,
            rating: None,
        }
    }

    fn ids(tracks: &[Track]) -> Vec<u64> {
        unique_songs(tracks).iter().map(|t| t.id).collect()
    }

    #[test]
    fn reads_the_first_named_artist() {
        assert_eq!(primary_artist("Nelly Furtado, Timbaland"), "Nelly Furtado");
        assert_eq!(primary_artist("Tyler, The Creator, Frank Ocean"), "Tyler, The Creator");
        assert_eq!(primary_artist("Earth, Wind & Fire"), "Earth, Wind & Fire");
    }

    #[test]
    fn shows_one_copy_of_a_song_and_the_best_one() {
        let loser = track(1, "Loser", Some("Tame Impala"));
        let again = Track { duration_ms: Some(201_000), ..track(2, "loser", Some("Tame Impala")) };
        let lossless = Track { quality_tag: QualityTag::Lossless, ..track(3, "Loser", Some("Tame Impala")) };
        assert_eq!(ids(&[loser.clone(), again, lossless]), [3]);

        let longer = Track { duration_ms: Some(260_000), ..track(4, "Loser", Some("Tame Impala")) };
        assert_eq!(ids(&[loser.clone(), longer]), [1, 4]);
        assert_eq!(ids(&[loser, track(5, "Loser", Some("Beck"))]), [1, 5]);
        assert_eq!(ids(&[track(6, "01", None), track(7, "01", None)]), [6, 7]);
    }

    #[test]
    fn groups_albums_and_artists() {
        let song = |id, title: &str, artist: &str, album: &str, track_no| Track {
            album: Some(album.into()),
            track_no: Some(track_no),
            ..track(id, title, Some(artist))
        };
        let library = [
            song(1, "Maneater", "Nelly Furtado", "Loose", 2),
            song(2, "Promiscuous", "Nelly Furtado, Timbaland", "Loose", 1),
            song(3, "Say It Right", "nelly furtado", "loose", 3),
            song(4, "Maneater", "Nelly Furtado", "Loose", 2),
        ];
        assert_eq!(artists(&library).len(), 1);
        let found = albums(&library);
        assert_eq!(found.len(), 1);
        let titles: Vec<_> = found[0].tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Promiscuous", "Maneater", "Say It Right"]);

        // A single and the full album both keep the song.
        let both = [song(5, "Dracula", "Tame Impala", "Dracula", 1), song(6, "Dracula", "Tame Impala", "Deadbeat", 1)];
        assert_eq!(albums(&both).len(), 2);
    }
}
