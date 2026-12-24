//! Carries out one request from a client.

use std::path::Path;

use anyhow::Result;
use omamusic_protocol::{Command, PlayerState, Response, Track};

use super::ipc::quit;
use crate::audio::engine::{Handle, Request};
use crate::audio::output;
use crate::discover::Discover;
use crate::import::{self, Importer};
use crate::library::Library;
use crate::lyrics;

pub(super) fn execute(
    command: Command,
    engine: &Handle,
    library: &Library,
    importer: &Importer,
    discover: &Discover,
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

pub(super) fn success(state: PlayerState, message: Option<String>) -> Response {
    Response { ok: true, message, state: Some(state), library: None, lyrics: None, found: None, devices: None }
}

pub(super) fn failure(message: String) -> Response {
    Response { ok: false, message: Some(message), state: None, library: None, lyrics: None, found: None, devices: None }
}
