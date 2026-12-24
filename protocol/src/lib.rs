//! IPC types shared by the daemon and its clients.
//!
//! Transport: one JSON object per line over a local socket, see [`socket_path`].

pub mod charts;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const SOCKET_NAME: &str = "omamusic.sock";

/// The local socket of each system, with the same interface on all of them.
pub mod socket {
    #[cfg(unix)]
    pub use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};
    #[cfg(windows)]
    pub use uds_windows::{UnixListener as Listener, UnixStream as Stream};
}

/// `$OMAMUSIC_SOCK` if set, else `omamusic.sock` in the user's private folder for it:
/// `$XDG_RUNTIME_DIR` on Linux, `~/Library/Application Support/omamusic` on macOS and
/// `%LOCALAPPDATA%\omamusic` on Windows.
pub fn socket_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("OMAMUSIC_SOCK") {
        return Some(path.into());
    }
    socket_folder().map(|dir| dir.join(SOCKET_NAME))
}

fn socket_folder() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    if cfg!(windows) {
        var("LOCALAPPDATA").map(|dir| dir.join("omamusic"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support/omamusic"))
    } else {
        var("XDG_RUNTIME_DIR")
    }
}

/// Where the program `name` sits beside `exe`. Release files carry the platform
/// in their names, so `omamusic-linux-x86_64` starts `omamusicd-linux-x86_64`,
/// and `omamusic.exe` starts `omamusicd.exe`.
pub fn sibling(exe: &Path, name: &str) -> PathBuf {
    let own = exe.file_name().and_then(|own| own.to_str()).unwrap_or_default();
    let platform = own.find('-').or_else(|| own.find('.')).map_or("", |start| &own[start..]);
    exe.with_file_name(format!("{name}{platform}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum QualityTag {
    Lossless,
    Compressed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackState {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// What happens at the end of a song or of the queue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    /// The whole queue starts over.
    All,
    /// The current song plays again.
    One,
}

/// Somewhere the sound can go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputDevice {
    /// Names the device in `set_device`; the same across restarts.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    #[serde(default)]
    pub album_artist: Option<String>,
    #[serde(default)]
    pub track_no: Option<u32>,
    #[serde(default)]
    pub disc_no: Option<u32>,
    #[serde(default)]
    pub year: Option<u32>,
    pub duration_ms: Option<u64>,
    pub sample_rate: u32,
    /// `None` for lossy codecs, which have no source bit depth.
    pub bit_depth: Option<u32>,
    pub codec: String,
    pub quality_tag: QualityTag,
    pub has_video: bool,
    pub art_path: Option<String>,
    pub video_url: Option<String>,
    #[serde(default)]
    pub genre: Option<String>,
    /// Stars, 1 to 5.
    #[serde(default)]
    pub rating: Option<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub state: PlaybackState,
    pub position_ms: u64,
    /// 0.0 to 1.0.
    pub volume: f32,
    pub bit_perfect: bool,
    pub track: Option<Track>,
    /// On a subscription this is only filled when `queue_rev` changes.
    pub queue: Vec<Track>,
    pub queue_rev: u64,
    /// Changes whenever folders, tracks or playlists do; refetch with `library`.
    pub library_rev: u64,
    pub scanning: bool,
    pub queue_index: Option<usize>,
    #[serde(default)]
    pub repeat: Repeat,
    /// The queue is in a random order; turning this off puts it back.
    #[serde(default)]
    pub shuffle: bool,
    /// Chosen output device; `None` follows the system's default.
    #[serde(default)]
    pub device: Option<String>,
    /// Songs are turned up or down to about the same loudness. Bit-perfect overrides it.
    #[serde(default)]
    pub levelling: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<QualityStatus>,
    /// Most recent playback problem, if any.
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import: Option<ImportStatus>,
    /// `None` while the Soulseek switch is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discover: Option<DiscoverStatus>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiscoverStatus {
    /// Signed in. Neither this nor `error` means still connecting.
    pub ready: bool,
    pub username: String,
    pub error: Option<String>,
    pub searching: bool,
    /// Changes when the search results do; refetch with `discover_results`.
    pub results_rev: u64,
    pub downloads: Vec<Download>,
    /// What other users can download from us.
    pub shared_files: u32,
    pub shared_folder: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadState {
    Queued,
    Downloading,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Download {
    pub id: u64,
    pub name: String,
    pub done: u64,
    pub size: u64,
    pub state: DownloadState,
    pub note: Option<String>,
}

/// One user's folder holding FLAC files that match a search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub user: String,
    pub name: String,
    /// The user has an upload slot free.
    pub free: bool,
    /// Bytes per second, as the user reports it.
    pub speed: u32,
    pub files: Vec<RemoteFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteFile {
    /// Names the file in `discover_download`.
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub seconds: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
}

/// The songs of a chart, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chart {
    pub songs: Vec<ChartSong>,
    /// When YouTube Music was last asked, in seconds since 1970.
    pub fetched_at: u64,
    /// YouTube Music could not be reached, so this is what was saved before.
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartSong {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// What `GetSong` downloads.
    pub video: String,
    /// The saved cover picture.
    pub cover: Option<String>,
    /// The song in the library, if it is there.
    pub track_id: Option<u64>,
}

/// Progress of the quality checks asked for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QualityStatus {
    pub running: bool,
    pub done: u32,
    pub total: u32,
    /// Changes when the results do; refetch with `quality_results`.
    pub revision: u64,
}

/// Whether a lossless file is what it says. A likelihood, never proof.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QualityReport {
    /// 1 to 10, or `None` where the file gives too little to go by.
    pub score: Option<u8>,
    /// The reasons, in words.
    pub findings: Vec<String>,
    pub sample_rate: u32,
    pub bit_depth: Option<u32>,
    /// The bits that are ever set, counted from the top.
    pub used_bits: u32,
    /// The frequency above which there is suddenly nothing.
    pub edge_hz: Option<u32>,
    /// Whether the audio matches the checksum stored in the file, for formats that have one.
    pub checksum: Option<bool>,
    /// Which version of the check said so; results of an older one are dropped.
    #[serde(default)]
    pub method: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Checked {
    pub track_id: u64,
    pub report: QualityReport,
}

/// Loudness over time and frequency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spectrogram {
    pub columns: u32,
    pub rows: u32,
    /// The frequency of the last row.
    pub max_hz: u32,
    /// Column by column, each from low to high: 0 is silence, 255 full scale.
    pub values: Vec<u8>,
}

/// Progress of a YouTube import, or how the last one ended.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportStatus {
    pub running: bool,
    /// Playlist or video title; empty until the link has been read.
    pub name: String,
    pub done: u32,
    pub total: u32,
    /// Songs that could not be saved, each with the reason.
    pub failed: Vec<String>,
    /// Why the whole import stopped.
    pub error: Option<String>,
    /// Something the listener should know, such as a list having been cut short.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// With paths: replace the queue and play. Without: resume.
    Play {
        #[serde(default)]
        paths: Vec<String>,
    },
    Pause,
    Toggle,
    Stop,
    Seek {
        position_ms: u64,
    },
    Next,
    Prev,
    SetVolume {
        volume: f32,
    },
    SetBitPerfect {
        enabled: bool,
    },
    Enqueue {
        paths: Vec<String>,
    },
    /// Replace the queue with library tracks and play from `start`.
    PlayTracks {
        ids: Vec<u64>,
        #[serde(default)]
        start: usize,
    },
    EnqueueTracks {
        ids: Vec<u64>,
    },
    /// Play the queue entry at `index`.
    Jump {
        index: usize,
    },
    Remove {
        index: usize,
    },
    /// Put library tracks right after the current one.
    PlayNext {
        ids: Vec<u64>,
    },
    /// Move the queue entry at `from` so that it ends up at `to`.
    Move {
        from: usize,
        to: usize,
    },
    SetRepeat {
        repeat: Repeat,
    },
    SetShuffle {
        enabled: bool,
    },
    /// List the output devices.
    Devices,
    /// Play through the device with this `id`, or the system default without one.
    SetDevice {
        #[serde(default)]
        id: Option<String>,
    },
    Library,
    AddFolder {
        path: String,
    },
    RemoveFolder {
        path: String,
    },
    CreatePlaylist {
        name: String,
    },
    DeletePlaylist {
        id: u64,
    },
    SetPlaylist {
        id: u64,
        track_ids: Vec<u64>,
    },
    /// Stop the daemon and close its clients.
    Quit,
    Status,
    /// Streams a `Response` whenever the state changes.
    Subscribe,
    Rescan,
    /// Save a YouTube video or playlist into the music folder.
    Import {
        url: String,
    },
    CancelImport,
    /// Words for the current track. `online` allows asking the lyrics service.
    Lyrics {
        online: bool,
    },
    /// The Soulseek switch.
    Discover {
        enabled: bool,
    },
    DiscoverSearch {
        query: String,
    },
    DiscoverResults,
    DiscoverDownload {
        ids: Vec<u64>,
    },
    /// Stop a download, or clear one that has ended.
    DiscoverCancel {
        id: u64,
    },
    /// Copy a library FLAC into the shared folder.
    Share {
        id: u64,
    },
    /// What has been played in the last `days`, or ever without it.
    Listening {
        #[serde(default)]
        days: Option<u32>,
    },
    /// Give a library track 1 to 5 stars; 0 takes its rating away.
    SetRating {
        id: u64,
        stars: u8,
    },
    /// Files and folders handed over, for instance by dropping them on the window: folders
    /// join the library, playlists and other players' libraries are imported, songs play.
    Open {
        paths: Vec<String>,
    },
    /// Check lossless songs, or with no `ids` the whole library. Those already checked are
    /// passed over unless `again`.
    CheckQuality {
        #[serde(default)]
        ids: Vec<u64>,
        #[serde(default)]
        again: bool,
    },
    CancelQuality,
    QualityResults,
    Spectrogram {
        id: u64,
    },
    SetLevelling {
        enabled: bool,
    },
    /// YouTube's top songs in a country, or in one of `charts::GENRES`.
    Chart {
        country: String,
        #[serde(default)]
        genre: Option<String>,
    },
    /// Download a song known by name; followed like `import`.
    GetSong {
        title: String,
        artist: String,
        video: String,
    },
    /// Look for a song on YouTube; `import` saves the one chosen.
    YoutubeSearch {
        query: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    /// Error text, or a warning such as rejected files.
    pub message: Option<String>,
    pub state: Option<PlayerState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<Library>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics: Option<Lyrics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<Vec<Folder>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<OutputDevice>>,
    /// Most played first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listening: Option<Vec<Played>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub videos: Option<Vec<Video>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Vec<Checked>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spectrogram: Option<Spectrogram>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<Chart>,
}

/// A song and how often it has been played. It is remembered after its file is gone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Played {
    /// Where it was when last played.
    pub path: String,
    pub title: String,
    pub artist: Option<String>,
    pub plays: u32,
}

/// One result of a YouTube search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    pub seconds: Option<u32>,
}

/// No lines and not instrumental means none were found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    /// The track these belong to, in case another has started meanwhile.
    pub path: String,
    pub instrumental: bool,
    pub lines: Vec<LyricsLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricsLine {
    /// When it is sung; `None` for untimed lyrics.
    pub at_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub folders: Vec<String>,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub track_ids: Vec<u64>,
}

/// `Response::message` on the last line a subscriber gets before the daemon exits.
pub const QUIT_MESSAGE: &str = "quit";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sibling_keeps_the_platform_suffix() {
        let beside = |exe: &str, name| sibling(Path::new(exe), name);
        assert_eq!(beside("/a/omamusic", "omamusicd"), Path::new("/a/omamusicd"));
        assert_eq!(beside("/a/omamusic-linux-x86_64", "omamusicd"), Path::new("/a/omamusicd-linux-x86_64"));
        assert_eq!(beside("/a-b/omamusicd-linux-x86_64", "omamusic"), Path::new("/a-b/omamusic-linux-x86_64"));
        assert_eq!(beside("/a/omamusic.exe", "omamusicd"), Path::new("/a/omamusicd.exe"));
    }

    #[test]
    fn wire_format() {
        assert_eq!(serde_json::to_string(&QualityTag::Lossless).unwrap(), r#""LOSSLESS""#);
        assert_eq!(serde_json::to_string(&QualityTag::Compressed).unwrap(), r#""COMPRESSED""#);
        assert_eq!(serde_json::from_str::<Command>(r#"{"cmd":"play"}"#).unwrap(), Command::Play { paths: vec![] });
        assert_eq!(
            serde_json::to_string(&Command::SetVolume { volume: 0.5 }).unwrap(),
            r#"{"cmd":"set_volume","volume":0.5}"#
        );
        assert_eq!(serde_json::to_string(&Repeat::All).unwrap(), r#""all""#);
        assert_eq!(
            serde_json::from_str::<Command>(r#"{"cmd":"set_device"}"#).unwrap(),
            Command::SetDevice { id: None }
        );
    }
}
