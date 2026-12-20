//! Desktop integration: MPRIS2 media keys, the fallback tray icon and Discord.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use mpris_server::{Metadata, PlaybackStatus, Player, Time, TrackId};
use omamusic_protocol::{PlaybackState, PlayerState};

use crate::discord;
use crate::engine::{Handle, Request};
use crate::library::Library;

pub fn start(engine: Handle, library: Library) {
    let show_on_discord = Arc::new(AtomicBool::new(library.discord()));
    discord::start(engine.clone(), show_on_discord.clone());
    start_tray(engine.clone(), library, show_on_discord);
    std::thread::spawn(move || {
        if let Err(e) = async_io::block_on(mpris(engine)) {
            eprintln!("MPRIS unavailable: {e}");
        }
    });
}

/// Shows the main window; the app itself ignores a second launch beyond that.
fn open_window() {
    let sibling = std::env::current_exe().ok().map(|exe| exe.with_file_name("omamusic"));
    let program = sibling.filter(|p| p.is_file()).unwrap_or_else(|| "omamusic".into());
    match std::process::Command::new(&program).spawn() {
        // Reap it so closed windows do not linger as zombies.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("cannot open {}: {e}", program.display()),
    }
}

/// The logo's pixel grid, scaled up without smoothing, as ARGB.
fn logo(scale: usize) -> ksni::Icon {
    let rows: Vec<&[u8]> = include_str!("../../../assets/logo.txt").lines().map(str::as_bytes).collect();
    let size = rows.len() * scale;
    let mut data = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let argb: u32 = match rows[y / scale][x / scale] {
                b'k' => 0xff0a0a0a,
                b'w' => 0xfff2f2f2,
                b'o' => 0xffff4d00,
                b'p' => 0xffff2e88,
                b'c' => 0xff19d3da,
                b'y' => 0xffffd400,
                _ => 0,
            };
            data.extend_from_slice(&argb.to_be_bytes());
        }
    }
    ksni::Icon { width: size as i32, height: size as i32, data }
}

struct Tray {
    engine: Handle,
    playing: bool,
    title: String,
    library: Library,
    show_on_discord: Arc<AtomicBool>,
}

impl Tray {
    fn send(&self, request: Request) {
        let _ = self.engine.call(request);
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "omamusic".into()
    }

    fn title(&self) -> String {
        "OmaMusic".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [1, 2].into_iter().map(logo).collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        // Hosts may render markup in tooltips.
        let title = self.title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        ksni::ToolTip { title: "OmaMusic".into(), description: title, ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        open_window();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        fn item(label: &str, action: fn(&mut Tray)) -> MenuItem<Tray> {
            StandardItem { label: label.into(), activate: Box::new(action), ..Default::default() }
                .into()
        }
        vec![
            item("Open", |_| open_window()),
            MenuItem::Separator,
            item(if self.playing { "Pause" } else { "Play" }, |t| t.send(Request::Toggle)),
            item("Next", |t| t.send(Request::Next)),
            item("Previous", |t| t.send(Request::Prev)),
            MenuItem::Separator,
            CheckmarkItem {
                label: "Show on Discord".into(),
                checked: self.show_on_discord.load(Relaxed),
                activate: Box::new(|t: &mut Tray| {
                    let enabled = !t.show_on_discord.load(Relaxed);
                    t.show_on_discord.store(enabled, Relaxed);
                    t.library.save_discord(enabled);
                }),
                ..Default::default()
            }
            .into(),
            item("Quit", |_| crate::ipc::quit()),
        ]
    }
}

fn start_tray(engine: Handle, library: Library, show_on_discord: Arc<AtomicBool>) {
    let tray =
        Tray { engine: engine.clone(), playing: false, title: String::new(), library, show_on_discord };
    let handle = match tray.assume_sni_available(true).spawn() {
        Ok(handle) => handle,
        Err(e) => return eprintln!("tray unavailable: {e}"),
    };
    std::thread::spawn(move || {
        let mut shown = (false, String::new());
        while let Ok(state) = engine.call(Request::Status) {
            let now = (
                state.state == PlaybackState::Playing,
                state.track.map(|t| t.title).unwrap_or_default(),
            );
            if now != shown {
                shown = now.clone();
                handle.update(|tray| (tray.playing, tray.title) = now);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

async fn mpris(engine: Handle) -> mpris_server::zbus::Result<()> {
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
    player.connect_raise(|_| open_window());
    player.connect_quit(|_| crate::ipc::quit());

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
                let elapsed = if state.state == PlaybackState::Playing {
                    at.elapsed().as_millis() as u64
                } else {
                    0
                };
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
