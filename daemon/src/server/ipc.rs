//! JSON-lines server on a user-private Unix socket.

use std::fs::{File, Permissions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use omamusic_protocol::{Command, PlayerState, QUIT_MESSAGE, Response};

use super::commands::{execute, failure, success};
use crate::audio::engine::{Handle, Request};
use crate::discover::Discover;
use crate::import::{self, Importer};
use crate::library::Library;

static QUITTING: AtomicBool = AtomicBool::new(false);

/// Tells subscribers to leave, then ends the process.
pub fn quit() {
    QUITTING.store(true, Relaxed);
    import::cancel();
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(600));
        std::process::exit(0);
    });
}

const MAX_LINE: u64 = 1 << 20;

pub struct Server {
    listener: UnixListener,
    /// Held for the daemon's lifetime; marks the single instance.
    _lock: File,
}

impl Server {
    pub fn bind(path: &Path) -> Result<Self> {
        let lock_path = PathBuf::from(format!("{}.lock", path.display()));
        let lock = File::create(&lock_path).with_context(|| format!("cannot create {}", lock_path.display()))?;
        if lock.try_lock().is_err() {
            bail!("omamusicd is already running");
        }
        // We hold the lock, so any existing socket is stale.
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        let listener = UnixListener::bind(path).with_context(|| format!("cannot bind {}", path.display()))?;
        std::fs::set_permissions(path, Permissions::from_mode(0o600))?;
        Ok(Server { listener, _lock: lock })
    }

    pub fn run(self, engine: Handle, library: Library) -> Result<()> {
        let importer = Importer::new(library.clone());
        let discover = Discover::new(library.clone());
        for stream in self.listener.incoming() {
            let stream = stream?;
            let engine = engine.clone();
            let library = library.clone();
            let importer = importer.clone();
            let discover = discover.clone();
            std::thread::spawn(move || {
                if let Err(e) = serve(stream, &engine, &library, &importer, &discover) {
                    // Clients hanging up is routine.
                    if e.downcast_ref::<std::io::Error>().is_none() {
                        eprintln!("ipc: {e:#}");
                    }
                }
            });
        }
        Ok(())
    }
}

fn serve(
    stream: UnixStream,
    engine: &Handle,
    library: &Library,
    importer: &Importer,
    discover: &Discover,
) -> Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        if (&mut reader).take(MAX_LINE).read_line(&mut line)? == 0 {
            return Ok(());
        }
        if !line.ends_with('\n') && line.len() as u64 == MAX_LINE {
            bail!("request line too long");
        }
        match serde_json::from_str::<Command>(&line) {
            Ok(Command::Subscribe) => return subscribe(&mut writer, engine, importer, discover),
            Ok(command) => {
                let mut response =
                    execute(command, engine, library, importer, discover).unwrap_or_else(|e| failure(format!("{e:#}")));
                if let Some(state) = &mut response.state {
                    state.import = importer.status();
                    state.discover = discover.status();
                }
                send(&mut writer, &response)?;
            }
            Err(e) => send(&mut writer, &failure(format!("bad request: {e}")))?,
        }
    }
}

fn subscribe(writer: &mut UnixStream, engine: &Handle, importer: &Importer, discover: &Discover) -> Result<()> {
    let mut last: Option<PlayerState> = None;
    let mut sent_rev = None;
    let mut quiet = 0;
    loop {
        if QUITTING.load(Relaxed) {
            let goodbye = Response { message: Some(QUIT_MESSAGE.into()), ..failure(String::new()) };
            return send(writer, &goodbye);
        }
        let mut state = engine.call(Request::Status)?;
        state.import = importer.status();
        state.discover = discover.status();
        quiet += 1;
        // The periodic resend notices clients that left while nothing changed.
        if last.as_ref() != Some(&state) || quiet >= 20 {
            last = Some(state.clone());
            if sent_rev == Some(state.queue_rev) {
                state.queue.clear();
            }
            sent_rev = Some(state.queue_rev);
            send(writer, &success(state, None))?;
            quiet = 0;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn send(writer: &mut UnixStream, response: &Response) -> Result<()> {
    let mut line = serde_json::to_string(response)?;
    line.push('\n');
    writer.write_all(line.as_bytes())?;
    Ok(())
}
