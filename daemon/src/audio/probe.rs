//! File acceptance rules and track probing.

use std::path::Path;

use anyhow::Result;
use omamusic_protocol::{QualityTag, Track};

use crate::audio::decode::Source;

pub const ALLOWED_EXTENSIONS: [&str; 10] = ["flac", "mp3", "mp4", "m4a", "wav", "aif", "aiff", "ogg", "oga", "opus"];

pub fn is_allowed(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ALLOWED_EXTENSIONS.iter().any(|a| e.eq_ignore_ascii_case(a)))
}

/// Classifies by the probed codec, never by file extension.
pub fn quality_for(codec: &str) -> QualityTag {
    // A-law and mu-law are filed under PCM but discard information.
    let lossless =
        matches!(codec, "flac" | "alac") || (codec.starts_with("pcm_") && !matches!(codec, "pcm_alaw" | "pcm_mulaw"));
    if lossless { QualityTag::Lossless } else { QualityTag::Compressed }
}

/// Fails for disallowed extensions and files with nothing to play: an audio stream
/// that cannot be decoded, or neither audio nor video.
pub fn probe(path: &Path) -> Result<Track> {
    Ok(Source::open(path)?.track().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_allowlist() {
        for ok in ["a.flac", "a.MP3", "/x/y.Mp4", "a.M4a", "a.wav", "a.AIFF", "a.ogg", "a.opus"] {
            assert!(is_allowed(Path::new(ok)), "{ok}");
        }
        for no in ["a.wma", "a.ape", "a", "flac", "a.flac.txt"] {
            assert!(!is_allowed(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn codec_classification() {
        for c in ["flac", "alac", "pcm_s16le", "pcm_f32le"] {
            assert_eq!(quality_for(c), QualityTag::Lossless, "{c}");
        }
        for c in ["mp3", "aac", "vorbis", "pcm_alaw", "adpcm_ms"] {
            assert_eq!(quality_for(c), QualityTag::Compressed, "{c}");
        }
    }
}
