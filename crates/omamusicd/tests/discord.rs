//! The daemon against a fake Discord client. Needs `ffmpeg`.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Child, Command as Process};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn read(discord: &mut UnixStream) -> Value {
    let mut header = [0; 8];
    discord.read_exact(&mut header).expect("no message from the daemon");
    let mut body = vec![0; u32::from_le_bytes(header[4..].try_into().unwrap()) as usize];
    discord.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

fn reply(discord: &mut UnixStream) {
    let body = json!({ "evt": null }).to_string();
    discord.write_all(&1u32.to_le_bytes()).unwrap();
    discord.write_all(&(body.len() as u32).to_le_bytes()).unwrap();
    discord.write_all(body.as_bytes()).unwrap();
}

fn accept(listener: &UnixListener) -> UnixStream {
    let (mut discord, _) = listener.accept().unwrap();
    discord.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    assert_eq!(read(&mut discord)["client_id"], "1584165160422219808");
    reply(&mut discord);
    discord
}

/// The activity in the next update; null when it clears.
fn activity(discord: &mut UnixStream) -> Value {
    let message = read(discord);
    reply(discord);
    assert_eq!(message["cmd"], "SET_ACTIVITY");
    message["args"]["activity"].clone()
}

fn command(socket: &Path, line: Value) {
    let mut stream = UnixStream::connect(socket).unwrap();
    writeln!(stream, "{line}").unwrap();
    let mut answer = [0; 1];
    stream.read_exact(&mut answer).unwrap();
}

#[test]
fn presence_follows_playback_and_reconnects() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("discord");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("music")).unwrap();
    let song = dir.join("song.flac");
    let made = Process::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=90"])
        .args(["-metadata", "title=A Song", "-metadata", "artist=Someone"])
        .arg(&song)
        .status()
        .unwrap();
    assert!(made.success());

    let listener = UnixListener::bind(dir.join("discord-ipc-0")).unwrap();
    let socket = dir.join("daemon.sock");
    // A private runtime directory and no session bus keep the real desktop out of it.
    let _daemon = Daemon(
        Process::new(env!("CARGO_BIN_EXE_omamusicd"))
            .env("XDG_RUNTIME_DIR", &dir)
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env_remove("OMAMUSIC_NO_DESKTOP")
            .env("OMAMUSIC_SOCK", &socket)
            .env("OMAMUSIC_OUTPUT", "null")
            .env("OMAMUSIC_HOME", dir.join("home"))
            .env("OMAMUSIC_MUSIC_DIR", dir.join("music"))
            .spawn()
            .unwrap(),
    );
    let started = Instant::now();
    while UnixStream::connect(&socket).is_err() {
        assert!(started.elapsed() < Duration::from_secs(10), "daemon did not start");
        std::thread::sleep(Duration::from_millis(20));
    }

    command(&socket, json!({ "cmd": "play", "paths": [song] }));
    let mut discord = accept(&listener);
    let shown = activity(&mut discord);
    assert_eq!((&shown["type"], &shown["details"], &shown["state"]), (&json!(2), &json!("A Song"), &json!("Someone")));
    assert_eq!(shown["assets"]["large_image"], "logo");
    let time = |v: &Value, key: &str| v["timestamps"][key].as_i64().unwrap();
    assert!((time(&shown, "end") - time(&shown, "start")).abs_diff(90_000) < 100);

    command(&socket, json!({ "cmd": "pause" }));
    assert!(activity(&mut discord).is_null());

    command(&socket, json!({ "cmd": "seek", "position_ms": 60_000 }));
    command(&socket, json!({ "cmd": "toggle" }));
    let resumed = activity(&mut discord);
    assert!((time(&shown, "start") - time(&resumed, "start")) > 45_000);

    // Discord restarts: the daemon notices and shows the song again.
    drop(discord);
    let mut discord = accept(&listener);
    assert_eq!(activity(&mut discord)["details"], "A Song");
}
