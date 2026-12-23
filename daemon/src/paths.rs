//! Where this system keeps the user's files, and how helper programs are started.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result};

#[derive(Clone, Copy)]
pub enum Kind {
    Data,
    Cache,
    Config,
}

impl Kind {
    /// The folder's name under `$OMAMUSIC_HOME`.
    fn name(self) -> &'static str {
        match self {
            Kind::Data => "data",
            Kind::Cache => "cache",
            Kind::Config => "config",
        }
    }
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn home() -> Option<PathBuf> {
    var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
}

/// The app's own folder of one kind: `$OMAMUSIC_HOME/<kind>` for tests, else the system's.
pub fn app_dir(kind: Kind) -> Result<PathBuf> {
    if let Some(own) = var("OMAMUSIC_HOME") {
        return Ok(own.join(kind.name()));
    }
    let base = if cfg!(windows) {
        // Settings follow the user between machines; the library does not.
        var(if matches!(kind, Kind::Config) { "APPDATA" } else { "LOCALAPPDATA" })
    } else if cfg!(target_os = "macos") {
        let folder = if matches!(kind, Kind::Cache) { "Library/Caches" } else { "Library/Application Support" };
        home().map(|home| home.join(folder))
    } else {
        let (xdg, fallback) = match kind {
            Kind::Data => ("XDG_DATA_HOME", ".local/share"),
            Kind::Cache => ("XDG_CACHE_HOME", ".cache"),
            Kind::Config => ("XDG_CONFIG_HOME", ".config"),
        };
        var(xdg).or_else(|| home().map(|home| home.join(fallback)))
    };
    let dir = base.context("the home folder is not set")?.join("omamusic");
    // Windows keeps data and cache under one root.
    Ok(if cfg!(windows) && matches!(kind, Kind::Cache) { dir.join("cache") } else { dir })
}

/// The listener's music folder; each download source keeps its own folder inside.
pub fn music_dir() -> Result<PathBuf> {
    var("OMAMUSIC_MUSIC_DIR").or_else(|| home().map(|home| home.join("Music"))).context("the home folder is not set")
}

/// Keeps Windows from opening a console window for a helper program.
pub fn hide_console(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000); // CREATE_NO_WINDOW
    command
}
