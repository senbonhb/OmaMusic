//! The window's side of `omamusicd`: connecting, starting it and following its state.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use omamusic_protocol::{Command, PlayerState, QUIT_MESSAGE, Response};
use tauri::{AppHandle, Emitter, Manager};

use crate::DAEMON_FLAG;

/// Last state from the subscription, with the queue kept filled in.
#[derive(Default)]
pub struct Latest(pub Mutex<Option<PlayerState>>);

pub fn connect() -> Result<UnixStream, String> {
    let path = omamusic_protocol::socket_path().ok_or("XDG_RUNTIME_DIR is not set")?;
    UnixStream::connect(path).map_err(|e| format!("cannot reach the audio daemon: {e}"))
}

pub fn request(stream: &mut UnixStream, command: &Command) -> Result<(), String> {
    let line = serde_json::to_string(command).map_err(|e| e.to_string())?;
    writeln!(stream, "{line}").map_err(|e| e.to_string())
}

/// `value` without the entries inside the AppImage mounted at `image`; `None` if
/// nothing else was there.
fn outside<'a>(value: &'a str, image: &str) -> Option<std::borrow::Cow<'a, str>> {
    if !value.contains(image) {
        return Some(value.into());
    }
    let kept: Vec<&str> = value.split(':').filter(|entry| !entry.is_empty() && !entry.starts_with(image)).collect();
    (!kept.is_empty()).then(|| kept.join(":").into())
}

/// An AppImage points library and Python paths into itself. The service runs
/// system programs such as `curl` and `yt-dlp`, which those would break.
fn leave_appimage(command: &mut std::process::Command) {
    let Some(image) = std::env::var("APPDIR").ok().filter(|dir| !dir.is_empty()) else { return };
    for (name, value) in std::env::vars_os() {
        let Some(value) = value.to_str() else { continue };
        match outside(value, &image) {
            Some(kept) if kept != value => drop(command.env(name, &*kept)),
            Some(_) => {}
            None => drop(command.env_remove(name)),
        }
    }
}

/// Detached, so it outlives the window.
fn spawn_daemon() {
    let exe = std::env::current_exe().ok();
    // Debug builds re-run themselves, so the daemon is never missing or stale.
    let (program, args, stderr) = match exe {
        Some(exe) if cfg!(debug_assertions) => (exe, &[DAEMON_FLAG][..], Stdio::inherit()),
        exe => {
            let sibling = exe.map(|exe| omamusic_protocol::sibling(&exe, "omamusicd"));
            (sibling.filter(|p| p.is_file()).unwrap_or_else(|| "omamusicd".into()), &[][..], Stdio::null())
        }
    };
    let mut command = std::process::Command::new(&program);
    leave_appimage(&mut command);
    let spawned = command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr).process_group(0).spawn();
    match spawned {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("cannot start {}: {e}", program.display()),
    }
}

/// Follows the daemon until it asks us to quit, restarting it if it vanishes.
pub fn follow(app: AppHandle) {
    loop {
        let stream = connect().or_else(|_| {
            spawn_daemon();
            std::thread::sleep(Duration::from_millis(600));
            connect()
        });
        if let Ok(mut stream) = stream
            && request(&mut stream, &Command::Subscribe).is_ok()
        {
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                let Ok(response) = serde_json::from_str::<Response>(&line) else { break };
                if response.message.as_deref() == Some(QUIT_MESSAGE) {
                    return app.exit(0);
                }
                let Some(mut state) = response.state else { continue };
                {
                    let latest = app.state::<Latest>();
                    let mut latest = latest.0.lock().unwrap();
                    if let Some(old) = latest.take()
                        && state.queue.is_empty()
                        && old.queue_rev == state.queue_rev
                    {
                        state.queue = old.queue;
                    }
                    *latest = Some(state.clone());
                }
                let _ = app.emit("player", state);
            }
        }
        // A restarted daemon counts revisions from scratch.
        *app.state::<Latest>().0.lock().unwrap() = None;
        let _ = app.emit("player", None::<PlayerState>);
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::outside;

    #[test]
    fn only_the_image_is_taken_out_of_a_path() {
        let image = "/tmp/.mount_x";
        assert_eq!(outside("/tmp/.mount_x/usr/bin/:/usr/bin", image).as_deref(), Some("/usr/bin"));
        assert_eq!(outside("/tmp/.mount_x/usr/lib/:", image), None);
        assert_eq!(outside("/home/me/lib:", image).as_deref(), Some("/home/me/lib:"));
    }
}
