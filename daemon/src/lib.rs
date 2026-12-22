use anyhow::{Context, Result};

pub mod audio;
mod desktop;
mod discover;
mod import;
mod library;
mod lyrics;
mod server;

use crate::audio::engine;
use crate::library::Library;
use crate::server::{ipc, media::MediaServer};

/// Runs the audio daemon until it is told to quit.
pub fn run() -> Result<()> {
    let path = omamusic_protocol::socket_path().context("XDG_RUNTIME_DIR is not set")?;
    // Bind first: it guarantees a single instance before the database is touched.
    let server = ipc::Server::bind(&path)?;
    let library = Library::open()?;
    let media = MediaServer::start().inspect_err(|e| eprintln!("video server: {e:#}")).ok();
    let engine = engine::spawn(media, library.clone());
    if std::env::var_os("OMAMUSIC_NO_DESKTOP").is_none() {
        desktop::start(engine.clone());
    }
    eprintln!("omamusicd listening on {}", path.display());
    server.run(engine, library)
}
