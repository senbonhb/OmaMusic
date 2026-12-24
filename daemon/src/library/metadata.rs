//! Tags and cover art.

use std::path::{Path, PathBuf};

use anyhow::Result;
use lofty::file::TaggedFileExt;
use lofty::tag::{Accessor, ItemKey};
use omamusic_protocol::Track;

use super::Library;
use crate::audio::probe::probe;
use crate::paths::hide_console;

impl Library {
    /// Probes the stream, then adds tags and cover art.
    pub(super) fn read_track(&self, path: &Path) -> Result<Track> {
        let mut track = probe(path)?;
        // Goes by the content when the extension is unfamiliar, such as `.oga`.
        let tags = lofty::probe::Probe::open(path).and_then(|probe| match probe.file_type() {
            Some(_) => probe.read(),
            None => probe.guess_file_type()?.read(),
        });
        match tags {
            Ok(file) => {
                if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
                    let text = |v: Option<std::borrow::Cow<'_, str>>| {
                        v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
                    };
                    if let Some(title) = text(tag.title()) {
                        track.title = title;
                    }
                    track.artist = text(tag.artist());
                    track.album = text(tag.album());
                    track.album_artist = text(tag.get_string(ItemKey::AlbumArtist).map(Into::into));
                    track.genre = text(tag.genre());
                    track.track_no = tag.track();
                    track.disc_no = tag.disk();
                    track.year = [ItemKey::RecordingDate, ItemKey::Year]
                        .into_iter()
                        .find_map(|k| tag.get_string(k)?.get(..4)?.parse().ok());
                    if let Some(picture) = tag.pictures().first() {
                        track.art_path = self.cache_art(picture.data());
                    }
                }
            }
            Err(e) => eprintln!("no tags in {}: {e}", path.display()),
        }
        if track.art_path.is_none() {
            if track.has_video {
                track.art_path = self.poster(path);
            } else if let Some(data) = folder_cover(path) {
                track.art_path = self.cache_art(&data);
            }
        }
        // A line break in a name or a tag would break the row it is shown in.
        let texts = [&mut track.artist, &mut track.album, &mut track.album_artist, &mut track.genre];
        for text in texts.into_iter().flatten().chain([&mut track.title]) {
            if text.contains(char::is_control) {
                *text = text.replace(char::is_control, " ");
            }
        }
        Ok(track)
    }

    /// Stores an image under its content hash and returns the file path.
    fn cache_art(&self, data: &[u8]) -> Option<String> {
        let extension = match data {
            [0xff, 0xd8, ..] => "jpg",
            [0x89, b'P', b'N', b'G', ..] => "png",
            _ => return None,
        };
        let file = self.0.art_dir.join(format!("{:016x}.{extension}", fnv1a(data)));
        if !file.exists() {
            std::fs::write(&file, data).ok()?;
        }
        file.to_str().map(String::from)
    }

    /// First video frame, if `ffmpeg` is installed.
    fn poster(&self, path: &Path) -> Option<String> {
        let mut command = std::process::Command::new("ffmpeg");
        let out = hide_console(&mut command)
            .args(["-nostdin", "-loglevel", "error", "-protocol_whitelist", "file", "-i"])
            .arg(path)
            .args(["-map", "0:v:0", "-frames:v", "1", "-vf", "scale='min(640,iw)':-2"])
            .args(["-f", "image2pipe", "-c:v", "mjpeg", "-"])
            .output()
            .ok()?;
        self.cache_art(&out.stdout)
    }
}

/// `cover.jpg` and friends, for albums without embedded art.
pub(super) fn folder_cover_path(track: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(track.parent()?).ok()?;
    entries.flatten().map(|e| e.path()).find(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        ["cover", "folder", "front"]
            .iter()
            .any(|stem| ["jpg", "jpeg", "png"].iter().any(|ext| name == format!("{stem}.{ext}")))
    })
}

fn folder_cover(track: &Path) -> Option<Vec<u8>> {
    let image = folder_cover_path(track)?;
    let meta = std::fs::metadata(&image).ok()?;
    (meta.is_file() && meta.len() < 20 << 20).then(|| std::fs::read(image).ok())?
}

/// Stable across runs, unlike the standard hasher.
fn fnv1a(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}
