use anyhow::{Context, Result};

pub mod audio;
mod charts;
#[cfg(target_os = "linux")]
mod desktop;
mod discover;
mod import;
mod library;
mod lyrics;
mod paths;
mod quality;
mod server;
mod transfer;

use crate::audio::engine;
use crate::library::Library;
use crate::server::{ipc, media::MediaServer};

/// Runs the audio daemon until it is told to quit.
pub fn run() -> Result<()> {
    let path = omamusic_protocol::socket_path()
        .context("no folder for the socket (is XDG_RUNTIME_DIR or the home folder set?)")?;
    // Bind first: it guarantees a single instance before the database is touched.
    let server = ipc::Server::bind(&path)?;
    let library = Library::open()?;
    let media = MediaServer::start().inspect_err(|e| eprintln!("video server: {e:#}")).ok();
    let engine = engine::spawn(media, library.clone());
    // Tray and media keys on Windows and macOS come with those releases.
    #[cfg(target_os = "linux")]
    if std::env::var_os("OMAMUSIC_NO_DESKTOP").is_none() {
        desktop::start(engine.clone());
    }
    eprintln!("omamusicd listening on {}", path.display());
    server.run(engine, library)
}
