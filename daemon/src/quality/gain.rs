//! How much to turn a song up or down so that songs play about equally loud.

use std::path::Path;

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use omamusic_protocol::Track;

use crate::library::Library;

/// The loudness ReplayGain 2 aims at, in LUFS.
const TARGET: f64 = -18.0;
/// No song is turned up by more than this, in dB.
const MOST: f64 = 12.0;

/// A gain in dB with the highest sample it applies to, 1 being full scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stated {
    pub db: f64,
    pub peak: f64,
}

/// What a file's ReplayGain tags say, for the song and for its album.
pub fn tagged(path: &Path) -> Option<(Stated, Option<Stated>)> {
    let file = lofty::read_from_path(path).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    let number = |key| {
        let text: &str = tag.get_string(key)?;
        text.trim().trim_end_matches("dB").trim_end_matches("db").trim().parse::<f64>().ok().filter(|n| n.is_finite())
    };
    let stated = |gain, peak| Some(Stated { db: number(gain)?, peak: number(peak).unwrap_or(0.0) });
    let track = stated(ItemKey::ReplayGainTrackGain, ItemKey::ReplayGainTrackPeak);
    let album = stated(ItemKey::ReplayGainAlbumGain, ItemKey::ReplayGainAlbumPeak);
    Some((track.or(album)?, album))
}

/// The factor to multiply samples by, never so large that they clip.
fn factor(stated: Stated) -> f32 {
    let factor = 10f64.powf(stated.db.min(MOST) / 20.0);
    let ceiling = if stated.peak > 0.0 { 1.0 / stated.peak } else { f64::INFINITY };
    factor.min(ceiling) as f32
}

pub fn from_loudness(lufs: f64, peak: f64) -> Stated {
    Stated { db: TARGET - lufs, peak }
}

/// The factor for `track`: 1 where nothing is known about it yet. With `as_album`, the whole
/// album is moved by one amount, which keeps its quiet songs quiet.
pub fn for_track(library: &Library, track: &Track, as_album: bool) -> f32 {
    let stated = match tagged(Path::new(&track.path)) {
        Some((song, album)) => Some(album.filter(|_| as_album).unwrap_or(song)),
        None => {
            let album = as_album.then(|| library.album_loudness(track)).flatten();
            album.or_else(|| library.loudness(&track.path)).map(|(lufs, peak)| from_loudness(lufs, peak))
        }
    };
    stated.map_or(1.0, factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_never_clips_and_is_bounded() {
        assert!((factor(from_loudness(-12.0, 1.0)) - 0.501).abs() < 0.001);
        // Turning a quiet song with a full-scale peak up would clip it.
        assert_eq!(factor(from_loudness(-24.0, 1.0)), 1.0);
        assert!((factor(from_loudness(-60.0, 0.01)) - 3.981).abs() < 0.001);
    }
}
