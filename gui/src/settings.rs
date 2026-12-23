//! Choices the window keeps between runs. Each is a file that is there or not.

use std::path::PathBuf;

/// The listener has turned off asking LRCLIB for lyrics.
pub const LYRICS_OFFLINE: &str = "lyrics-offline";
/// Search results are shown as tiles.
pub const DISCOVER_GRID: &str = "discover-grid";

/// The daemon's config folder, or the one under `$OMAMUSIC_HOME` for tests.
fn file(name: &str) -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let folder = var("OMAMUSIC_HOME").map(|home| home.join("config")).or_else(|| {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|home| home.join(".config"))).map(|dir| dir.join("omamusic"))
    });
    folder.map(|folder| folder.join(name))
}

pub fn is_set(name: &str) -> bool {
    file(name).is_some_and(|file| file.exists())
}

pub fn set(name: &str, on: bool) {
    let Some(file) = file(name) else { return };
    let done = if on {
        file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, ""))
    } else {
        std::fs::remove_file(&file)
    };
    if let Err(e) = done
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("cannot save the setting {name}: {e}");
    }
}
