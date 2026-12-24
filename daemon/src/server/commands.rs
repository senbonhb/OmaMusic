//! Carries out one request from a client.

use std::path::Path;

use anyhow::Result;
use omamusic_protocol::{Command, PlayerState, Response, Track};

use super::ipc::quit;
use crate::audio::engine::{Handle, Request};
use crate::audio::output;
use crate::charts;
use crate::discover::Discover;
use crate::import::{self, Importer};
use crate::library::Library;
use crate::lyrics;
use crate::quality::Analyzer;
use crate::transfer;

pub(super) fn execute(
    command: Command,
    engine: &Handle,
    library: &Library,
    importer: &Importer,
    discover: &Discover,
    analyzer: &Analyzer,
) -> Result<Response> {
    let mut warning = None;
    let request = match command {
        Command::Play { paths } if paths.is_empty() => Request::Resume,
        Command::Enqueue { paths } if paths.is_empty() => {
            return Ok(failure("no files given".into()));
        }
        Command::Play { paths } => {
            let (tracks, rejected) = probe_all(&paths, library);
            if tracks.is_empty() {
                return Ok(failure(rejected.unwrap_or_default()));
            }
            warning = rejected;
            Request::Load(tracks, 0)
        }
        Command::Enqueue { paths } => {
            let (tracks, rejected) = probe_all(&paths, library);
            if tracks.is_empty() {
                return Ok(failure(rejected.unwrap_or_default()));
            }
            warning = rejected;
            Request::Enqueue(tracks)
        }
        Command::PlayTracks { ids, start } => {
            let tracks = library.tracks_by_id(&ids)?;
            if tracks.is_empty() {
                return Ok(failure("no such tracks".into()));
            }
            Request::Load(tracks, start)
        }
        Command::EnqueueTracks { ids } => Request::Enqueue(library.tracks_by_id(&ids)?),
        Command::Jump { index } => Request::Jump(index),
        Command::Remove { index } => Request::Remove(index),
        Command::PlayNext { ids } => Request::PlayNext(library.tracks_by_id(&ids)?),
        Command::Move { from, to } => Request::Move(from, to),
        Command::SetRepeat { repeat } => Request::Repeat(repeat),
        Command::SetShuffle { enabled } => Request::Shuffle(enabled),
        Command::SetDevice { id } => Request::Device(id),
        Command::Devices => {
            let devices = Some(output::devices());
            return Ok(Response { devices, ..success(engine.call(Request::Status)?, None) });
        }
        Command::Pause => Request::Pause,
        Command::Toggle => Request::Toggle,
        Command::Stop => Request::Stop,
        Command::Seek { position_ms } => Request::Seek(position_ms),
        Command::Next => Request::Next,
        Command::Prev => Request::Prev,
        Command::SetVolume { volume } => Request::Volume(volume),
        Command::SetBitPerfect { enabled } => Request::BitPerfect(enabled),
        Command::Status | Command::Subscribe => Request::Status,
        Command::Library => {
            let data = library.snapshot()?;
            return Ok(Response { library: Some(data), ..success(engine.call(Request::Status)?, None) });
        }
        Command::Lyrics { online } => {
            let state = engine.call(Request::Status)?;
            let Some(track) = state.track.as_ref() else { return Ok(failure("nothing is playing".into())) };
            let words = lyrics::find(library, track, online)?;
            return Ok(Response { lyrics: Some(words), ..success(state, None) });
        }
        Command::Import { url } => {
            importer.start(&url)?;
            Request::Status
        }
        Command::CancelImport => {
            import::cancel();
            Request::Status
        }
        Command::Discover { enabled } => {
            discover.set_enabled(enabled)?;
            Request::Status
        }
        Command::DiscoverSearch { query } => {
            discover.search(&query)?;
            Request::Status
        }
        Command::DiscoverResults => {
            let found = Some(discover.results());
            return Ok(Response { found, ..success(engine.call(Request::Status)?, None) });
        }
        Command::DiscoverDownload { ids } => {
            discover.download(&ids)?;
            Request::Status
        }
        Command::DiscoverCancel { id } => {
            discover.cancel(id);
            Request::Status
        }
        Command::Share { id } => {
            warning = Some(discover.share(id)?);
            Request::Status
        }
        Command::Listening { days } => {
            let listening = Some(library.listening(days)?);
            return Ok(Response { listening, ..success(engine.call(Request::Status)?, None) });
        }
        Command::YoutubeSearch { query } => {
            let videos = Some(import::search_videos(&query)?);
            return Ok(Response { videos, ..success(engine.call(Request::Status)?, None) });
        }
        Command::SetRating { id, stars } => {
            library.set_rating(id, stars)?;
            Request::Status
        }
        Command::Open { paths } => {
            let (songs, message) = open(&paths, library);
            warning = message;
            if songs.is_empty() { Request::Status } else { Request::Load(songs, 0) }
        }
        Command::CheckQuality { ids, again } => {
            if analyzer.check(&ids, again)? == 0 && ids.is_empty() {
                let news = "Every lossless song has been checked already.".to_string();
                return Ok(success(engine.call(Request::Status)?, Some(news)));
            }
            Request::Status
        }
        Command::CancelQuality => {
            analyzer.cancel();
            Request::Status
        }
        Command::QualityResults => {
            let quality = Some(library.quality_results()?);
            return Ok(Response { quality, ..success(engine.call(Request::Status)?, None) });
        }
        Command::Spectrogram { id } => {
            let spectrogram = Some(analyzer.spectrogram(id)?);
            return Ok(Response { spectrogram, ..success(engine.call(Request::Status)?, None) });
        }
        Command::SetLevelling { enabled } => Request::Levelling(enabled),
        Command::Chart { country, genre } => {
            let chart = Some(charts::chart(library, &country, genre.as_deref())?);
            return Ok(Response { chart, ..success(engine.call(Request::Status)?, None) });
        }
        Command::GetSong { title, artist, video } => {
            importer.start_song(&title, &artist, &video)?;
            Request::Status
        }
        Command::Rescan => {
            library.rescan();
            Request::Status
        }
        Command::AddFolder { path } => {
            library.add_folder(Path::new(&path))?;
            Request::Status
        }
        Command::RemoveFolder { path } => {
            library.remove_folder(&path)?;
            Request::Status
        }
        Command::CreatePlaylist { name } => {
            library.create_playlist(&name)?;
            Request::Status
        }
        Command::DeletePlaylist { id } => {
            library.delete_playlist(id)?;
            Request::Status
        }
        Command::SetPlaylist { id, track_ids } => {
            library.set_playlist(id, &track_ids)?;
            Request::Status
        }
        Command::Quit => {
            quit();
            Request::Shutdown
        }
    };
    Ok(success(engine.call(request)?, warning))
}

/// Adds folders, imports playlists, and returns the songs to play with what there is to say.
fn open(paths: &[String], library: &Library) -> (Vec<Track>, Option<String>) {
    let mut songs = Vec::new();
    let mut said = Vec::new();
    for text in paths {
        let path = Path::new(text);
        let name = path.file_name().map_or(text.into(), |name| name.to_string_lossy());
        let problem = if path.is_dir() {
            library.add_folder(path).err()
        } else if transfer::reads(path) {
            transfer::import(library, path).map(|report| said.push(report)).err()
        } else {
            songs.push(text.clone());
            None
        };
        if let Some(e) = problem {
            said.push(format!("{name}: {e:#}"));
        }
    }
    let (songs, rejected) = probe_all(&songs, library);
    said.extend(rejected);
    (songs, (!said.is_empty()).then(|| said.join(" ")))
}

fn probe_all(paths: &[String], library: &Library) -> (Vec<Track>, Option<String>) {
    let mut tracks = Vec::new();
    let mut rejected = Vec::new();
    for path in paths {
        if !Path::new(path).is_absolute() {
            rejected.push(format!("{path}: path must be absolute"));
            continue;
        }
        match library.track_for(Path::new(path)) {
            Ok(track) => tracks.push(track),
            Err(e) => rejected.push(format!("{path}: {e:#}")),
        }
    }
    (tracks, (!rejected.is_empty()).then(|| format!("rejected: {}", rejected.join("; "))))
}

fn empty() -> Response {
    Response {
        ok: false,
        message: None,
        state: None,
        library: None,
        lyrics: None,
        found: None,
        devices: None,
        listening: None,
        videos: None,
        quality: None,
        spectrogram: None,
        chart: None,
    }
}

pub(super) fn success(state: PlayerState, message: Option<String>) -> Response {
    Response { ok: true, message, state: Some(state), ..empty() }
}

pub(super) fn failure(message: String) -> Response {
    Response { ok: false, message: Some(message), ..empty() }
}
