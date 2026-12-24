//! Decides whether a song found elsewhere is the one Spotify listed. It would
//! rather skip a song than save the wrong recording.

use std::collections::BTreeSet;

use super::spotify::Track;

const TOLERANCE_MS: u64 = 3000;

/// Words that mean a different recording.
const VERSIONS: [&str; 15] = [
    "remix",
    "live",
    "demo",
    "acoustic",
    "instrumental",
    "cover",
    "karaoke",
    "sped",
    "slowed",
    "reverb",
    "nightcore",
    "edit",
    "mix",
    "unplugged",
    "taylors",
];
/// Words that, like the ones above, mark a bracketed or dashed part as not being the title.
const DECORATIONS: [&str; 12] = [
    "feat",
    "ft",
    "with",
    "remaster",
    "remastered",
    "version",
    "from",
    "mono",
    "stereo",
    "deluxe",
    "bonus",
    "soundtrack",
];

#[derive(Debug)]
pub struct Candidate {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub duration_ms: u64,
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('&', " and ")
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// The bare title, and which kind of version it is.
pub fn split(title: &str) -> (String, BTreeSet<&'static str>) {
    let mut segments = Vec::new();
    let mut rest = title;
    // "Song - 2009 Remaster"
    if let Some((head, tail)) = rest.split_once(" - ") {
        segments.push(tail);
        rest = head;
    }
    let mut pieces: Vec<&str> = rest.split(['(', ')', '[', ']']).collect();
    pieces.extend(segments);

    let mut name = String::new();
    let mut versions = BTreeSet::new();
    for (i, piece) in pieces.into_iter().enumerate() {
        let words = words(piece);
        let found: Vec<&str> = VERSIONS.into_iter().filter(|v| words.iter().any(|w| w == v)).collect();
        // The first piece is always the title, so "Live and Let Die" stays itself.
        let decoration = i > 0 && (!found.is_empty() || words.iter().any(|w| DECORATIONS.contains(&w.as_str())));
        if decoration {
            versions.extend(found);
        } else {
            name.extend(words);
        }
    }
    (name, versions)
}

/// The names a credit may stand for: all of it, and each party to it.
fn credits(artists: &str) -> Vec<String> {
    let mut parties = artists.to_lowercase();
    for joint in [" feat. ", " ft. ", " featuring ", " & ", " x ", " and ", "; ", ", "] {
        parties = parties.replace(joint, "\u{1}");
    }
    std::iter::once(artists)
        .chain(parties.split('\u{1}'))
        .map(|name| words(name).concat())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Whether two credits have an artist in common, however each joins its names.
pub fn same_artist(one: &str, other: &str) -> bool {
    let other = credits(other);
    credits(one).iter().any(|name| other.contains(name))
}

pub fn same_title(wanted: &str, found: &str) -> bool {
    split(wanted).0 == split(found).0
}

/// Why a candidate is not the song. Later variants are nearer misses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mismatch {
    Title,
    Artist,
    Version,
    Length { off_ms: u64 },
}

impl Mismatch {
    pub fn nearer_than(self, other: Self) -> bool {
        let rank = |m| match m {
            Mismatch::Title => (0, 0),
            Mismatch::Artist => (1, 0),
            Mismatch::Version => (2, 0),
            Mismatch::Length { off_ms } => (3, u64::MAX - off_ms),
        };
        rank(self) > rank(other)
    }
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Mismatch::Title => write!(f, "no song with that title"),
            Mismatch::Artist => write!(f, "the artist differs"),
            Mismatch::Version => write!(f, "only a different version was found"),
            Mismatch::Length { off_ms } => write!(f, "the length differs by {} s", off_ms.div_ceil(1000)),
        }
    }
}

/// How far off `found` is in milliseconds, or why it is not the same song.
pub fn check(wanted: &Track, found: &Candidate) -> Result<u64, Mismatch> {
    let (name, versions) = split(&wanted.title);
    let (other_name, other_versions) = split(&found.title);
    if name != other_name {
        return Err(Mismatch::Title);
    }
    let artist = |a: &String| words(a).concat();
    if !wanted.artists.iter().any(|a| found.artists.iter().any(|b| artist(a) == artist(b))) {
        return Err(Mismatch::Artist);
    }
    if versions != other_versions {
        return Err(Mismatch::Version);
    }
    let off = wanted.duration_ms.abs_diff(found.duration_ms);
    if off > TOLERANCE_MS {
        return Err(Mismatch::Length { off_ms: off });
    }
    Ok(off)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(title: &str) -> Track {
        Track { id: String::new(), title: title.into(), artists: vec!["Ashe".into()], duration_ms: 200_000 }
    }

    fn found(title: &str, artist: &str, duration_ms: u64) -> Candidate {
        Candidate { id: String::new(), title: title.into(), artists: vec![artist.into()], duration_ms }
    }

    #[test]
    fn accepts_the_same_recording() {
        for (ours, theirs) in [
            ("Stop The Wedding!", "Stop the Wedding"),
            ("Hungry Like the Wolf - 2009 Remaster", "Hungry Like the Wolf (2009 Remaster)"),
            ("Song (feat. Guest)", "Song"),
            ("(I Can't Get No) Satisfaction - Mono Version", "(I Can’t Get No) Satisfaction"),
            ("Live and Let Die", "Live and Let Die"),
            ("Rock & Roll", "Rock and Roll"),
        ] {
            assert!(check(&wanted(ours), &found(theirs, "ASHE", 201_000)).is_ok(), "{ours} / {theirs}");
        }
    }

    #[test]
    fn matches_artists_however_they_are_joined() {
        assert!(same_artist("Karan Aujla & MXRCI", "Karan Aujla"));
        assert!(same_artist("Simon & Garfunkel", "Simon and Garfunkel"));
        assert!(same_artist("Sachin-Jigar, Arijit Singh & Kumaar", "Arijit Singh"));
        assert!(!same_artist("Karan Aujla", "Karan Johar"));
    }

    #[test]
    fn rejects_other_versions_artists_and_lengths() {
        for other in ["Song (VANDL Remix)", "Song - Live", "Song (Original Piano Demo)", "Song [Sped Up]"] {
            assert!(check(&wanted("Song"), &found(other, "Ashe", 200_000)).is_err(), "{other}");
        }
        // Asking for the remix accepts the remix, and not the original.
        assert!(check(&wanted("Song - VANDL Remix"), &found("Song (VANDL Remix)", "Ashe", 200_000)).is_ok());
        assert!(check(&wanted("Song - VANDL Remix"), &found("Song", "Ashe", 200_000)).is_err());
        assert!(check(&wanted("Song"), &found("Song", "Someone Else", 200_000)).is_err());
        assert_eq!(check(&wanted("Song"), &found("Song", "Ashe", 205_000)), Err(Mismatch::Length { off_ms: 5000 }));
        assert!(Mismatch::Length { off_ms: 5000 }.nearer_than(Mismatch::Artist));
        assert!(Mismatch::Length { off_ms: 5000 }.nearer_than(Mismatch::Length { off_ms: 9000 }));
        assert!(check(&wanted("Song"), &found("Other Song", "Ashe", 200_000)).is_err());
    }
}
