//! The window's side of `omamusicd`: connecting, starting it and following its state.

use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;
use std::time::Duration;

use async_channel::Sender;
use omamusic_protocol::socket::Stream;
use omamusic_protocol::{Command, PlayerState, QUIT_MESSAGE, Response};

pub const DAEMON_FLAG: &str = "--daemon";

pub enum Update {
    State(Box<PlayerState>),
    /// The daemon went away; it is being restarted.
    Gone,
    /// The daemon asked its clients to close.
    Quit,
}

fn connect() -> Result<Stream, String> {
    let path = omamusic_protocol::socket_path().ok_or("no folder for the daemon's socket")?;
    Stream::connect(path).map_err(|e| format!("cannot reach the audio daemon: {e}"))
}

fn send(stream: &mut Stream, command: &Command) -> Result<(), String> {
    let line = serde_json::to_string(command).map_err(|e| e.to_string())?;
    writeln!(stream, "{line}").map_err(|e| e.to_string())
}

/// Sends one command and waits for its reply. Blocks, so call it off the UI thread.
pub fn request(command: &Command) -> Result<Response, String> {
    let mut stream = connect()?;
    send(&mut stream, command)?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(|e| e.to_string())?;
    let mut response: Response =
        serde_json::from_str(&reply).map_err(|e| format!("bad reply from the audio daemon: {e}"))?;
    response.message = response.message.map(plain);
    Ok(response)
}

/// What the daemon said, in words for the listener.
fn plain(message: String) -> String {
    // An older daemon, still running from before, answers a newer command this way.
    if message.starts_with("bad request: unknown variant") {
        "The audio service that is running is older than this window. Choose Quit OmaMusic, then \
         start it again."
            .into()
    } else {
        message
    }
}

/// The part of a reply a command's sender reads. The rest carries the whole queue, which there
/// is no use in building.
#[derive(serde::Deserialize)]
struct Outcome {
    message: Option<String>,
}

/// Sends a command and returns what the daemon had to say about it. Blocks, like `request`.
pub fn tell(command: &Command) -> Result<Option<String>, String> {
    let mut stream = connect()?;
    send(&mut stream, command)?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(|e| e.to_string())?;
    let outcome: Outcome = serde_json::from_str(&reply).map_err(|e| format!("bad reply from the audio daemon: {e}"))?;
    Ok(outcome.message.map(plain))
}

/// Detached, so it outlives the window.
fn spawn_daemon() {
    let exe = std::env::current_exe().ok();
    // A package puts the daemon beside the window. Without one there, and in debug builds, the
    // window runs itself as the daemon: an older `omamusicd` on the PATH would not know it.
    let sibling = exe
        .as_deref()
        .filter(|_| !cfg!(debug_assertions))
        .map(|exe| omamusic_protocol::sibling(exe, "omamusicd"))
        .filter(|path| path.is_file());
    let (program, args, stderr) = match (sibling, exe) {
        (Some(daemon), _) => (daemon, &[][..], Stdio::null()),
        (None, Some(exe)) => (exe, &[DAEMON_FLAG][..], Stdio::inherit()),
        (None, None) => ("omamusicd".into(), &[][..], Stdio::null()),
    };
    let mut command = std::process::Command::new(&program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
    let spawned = command.spawn();
    match spawned {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("cannot start {}: {e}", program.display()),
    }
}

/// Follows the daemon until it asks us to quit, restarting it if it vanishes.
pub fn follow(updates: Sender<Update>) {
    loop {
        let stream = connect().or_else(|_| {
            spawn_daemon();
            std::thread::sleep(Duration::from_millis(600));
            connect()
        });
        if let Ok(mut stream) = stream
            && send(&mut stream, &Command::Subscribe).is_ok()
        {
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                let Ok(response) = serde_json::from_str::<Response>(&line) else { break };
                if response.message.as_deref() == Some(QUIT_MESSAGE) {
                    let _ = updates.send_blocking(Update::Quit);
                    return;
                }
                if let Some(state) = response.state
                    && updates.send_blocking(Update::State(Box::new(state))).is_err()
                {
                    return;
                }
            }
        }
        if updates.send_blocking(Update::Gone).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
