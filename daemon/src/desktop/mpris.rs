//! MPRIS2: media keys and desktop media widgets.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use mpris_server::{LoopStatus, Metadata, PlaybackStatus, Player, Time, TrackId};
use omamusic_protocol::{PlaybackState, PlayerState, Repeat};

use super::open_window;
use crate::audio::engine::{Handle, Request};

pub(super) async fn run(engine: Handle) -> mpris_server::zbus::Result<()> {
    let player = Rc::new(
        Player::builder("omamusic")
            .identity("OmaMusic")
            .can_play(true)
            .can_pause(true)
            .can_go_next(true)
            .can_go_previous(true)
            .can_seek(true)
            .can_control(true)
            .can_raise(true)
            .can_quit(true)
            .build()
            .await?,
    );

    fn send(engine: &Handle, request: Request) {
        let _ = engine.call(request);
    }
    let e = engine.clone();
    player.connect_play(move |_| send(&e, Request::Resume));
    let e = engine.clone();
    player.connect_pause(move |_| send(&e, Request::Pause));
    let e = engine.clone();
    player.connect_play_pause(move |_| send(&e, Request::Toggle));
    let e = engine.clone();
    player.connect_stop(move |_| send(&e, Request::Stop));
    let e = engine.clone();
    player.connect_next(move |_| send(&e, Request::Next));
    let e = engine.clone();
    player.connect_previous(move |_| send(&e, Request::Prev));
    let e = engine.clone();
    player.connect_set_volume(move |_, v| send(&e, Request::Volume(v as f32)));
    let e = engine.clone();
    player.connect_seek(move |_, offset| {
        if let Ok(state) = e.call(Request::Status) {
            let target = state.position_ms as i64 + offset.as_millis();
            send(&e, Request::Seek(target.max(0) as u64));
        }
    });
    let e = engine.clone();
    player.connect_set_position(move |_, _, position| {
        send(&e, Request::Seek(position.as_millis().max(0) as u64));
    });
    let e = engine.clone();
    player.connect_set_shuffle(move |_, enabled| send(&e, Request::Shuffle(enabled)));
    let e = engine.clone();
    player.connect_set_loop_status(move |_, status| {
        let repeat = match status {
            LoopStatus::None => Repeat::Off,
            LoopStatus::Playlist => Repeat::All,
            LoopStatus::Track => Repeat::One,
        };
        send(&e, Request::Repeat(repeat));
    });
    player.connect_raise(|_| open_window());
    let e = engine.clone();
    player.connect_quit(move |_| {
        send(&e, Request::Shutdown);
        crate::server::ipc::quit();
    });

    let updates = async {
        let mut shown = None;
        let mut previous: Option<(u64, std::time::Instant)> = None;
        while let Ok(state) = engine.call(Request::Status) {
            let before = shown.clone();
            publish(&player, &state, &mut shown).await?;
            // Clients count time themselves; tell them when it jumped.
            if let Some((position, at)) = previous
                && before == shown
            {
                let elapsed = if state.state == PlaybackState::Playing { at.elapsed().as_millis() as u64 } else { 0 };
                if state.position_ms.abs_diff(position + elapsed) > 1500 {
                    player.seeked(Time::from_millis(state.position_ms as i64)).await?;
                }
            }
            previous = Some((state.position_ms, std::time::Instant::now()));
            async_io::Timer::after(Duration::from_millis(500)).await;
        }
        Ok(())
    };
    let serve = async {
        player.run().await;
        Ok(())
    };
    futures_lite::future::or(serve, updates).await
}

async fn publish(
    player: &Player,
    state: &PlayerState,
    shown: &mut Option<(u64, String)>,
) -> mpris_server::zbus::Result<()> {
    let status = match state.state {
        PlaybackState::Playing => PlaybackStatus::Playing,
        PlaybackState::Paused => PlaybackStatus::Paused,
        PlaybackState::Stopped => PlaybackStatus::Stopped,
    };
    if player.playback_status() != status {
        player.set_playback_status(status).await?;
    }
    if (player.volume() - f64::from(state.volume)).abs() > 0.001 {
        player.set_volume(f64::from(state.volume)).await?;
    }
    player.set_position(Time::from_millis(state.position_ms as i64));
    player.set_shuffle(state.shuffle).await?;
    let repeat = match state.repeat {
        Repeat::Off => LoopStatus::None,
        Repeat::All => LoopStatus::Playlist,
        Repeat::One => LoopStatus::Track,
    };
    player.set_loop_status(repeat).await?;

    let key = state.track.as_ref().map(|t| (t.id, t.path.clone()));
    if *shown != key {
        *shown = key;
        let mut metadata = Metadata::new();
        if let Some(t) = &state.track {
            let id = format!("/org/omamusic/track/{}", state.queue_index.unwrap_or(0));
            metadata.set_trackid(TrackId::try_from(id).ok());
            metadata.set_title(Some(t.title.clone()));
            metadata.set_artist(t.artist.clone().map(|a| vec![a]));
            metadata.set_album(t.album.clone());
            metadata.set_length(t.duration_ms.map(|d| Time::from_millis(d as i64)));
            metadata.set_art_url(t.art_path.as_deref().map(|p| file_url(Path::new(p))));
        }
        player.set_metadata(metadata).await?;
    }
    Ok(())
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                url.push(char::from(*byte));
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}
