//! Choices the window keeps between runs. Each is a file that is there or not.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

/// The listener has turned off asking LRCLIB for lyrics.
pub const LYRICS_OFFLINE: &str = "lyrics-offline";
/// Search results are shown as tiles.
pub const DISCOVER_GRID: &str = "discover-grid";
/// How narrow a card may be in the grids.
pub const CARD_SIZE: &str = "card-size";
/// The stretch of time "Your listening" shows.
pub const LISTENING_PERIOD: &str = "listening-period";
/// Which part of Discover was last looked at.
pub const DISCOVER_TAB: &str = "discover-tab";
/// The genre and country of the chart on Discover.
pub const CHART_GENRE: &str = "chart-genre";
pub const CHART_COUNTRY: &str = "chart-country";
/// The quality check shows its numbers and a spectrogram.
pub const DEV_MODE: &str = "dev-mode";
/// The 2.x window's choices have been brought over.
const IMPORTED: &str = "imported-2x";

/// The daemon's config folder, or the one under `$OMAMUSIC_HOME` for tests.
fn file(name: &str) -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let folder = var("OMAMUSIC_HOME").map(|home| home.join("config")).or_else(|| {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|home| home.join(".config"))).map(|dir| dir.join("omamusic"))
    });
    folder.map(|folder| folder.join(name))
}

/// Carries the 2.x window's choices over, once. It kept them in its web view's storage, and
/// someone who had turned online lyrics off must not find them on again.
pub fn import_old() {
    // Tests keep away from the real account.
    if std::env::var_os("OMAMUSIC_HOME").is_some() || is_set(IMPORTED) {
        return;
    }
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let Some(data) = var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share"))) else { return };
    for (name, on) in old_choices(&data.join("dev.omamusic.desktop/localstorage/tauri_localhost_0.localstorage")) {
        set(name, on);
    }
    set(IMPORTED, true);
}

fn old_choices(storage: &Path) -> Vec<(&'static str, bool)> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
    let Ok(storage) = Connection::open_with_flags(storage, flags) else { return Vec::new() };
    // The web view stores text as UTF-16.
    let read = |key: &str| {
        let bytes: Vec<u8> =
            storage.query_row("SELECT value FROM ItemTable WHERE key = ?1", [key], |row| row.get(0)).ok()?;
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        String::from_utf16(&units).ok()
    };
    let mut choices = Vec::new();
    if read("lyrics-offline").is_some_and(|value| value == "true") {
        choices.push((LYRICS_OFFLINE, true));
    }
    if read("discover-view").is_some_and(|value| value == "grid") {
        choices.push((DISCOVER_GRID, true));
    }
    choices
}

pub fn is_set(name: &str) -> bool {
    file(name).is_some_and(|file| file.exists())
}

/// A choice that is a word.
pub fn text(name: &str) -> Option<String> {
    let text = std::fs::read_to_string(file(name)?).ok()?;
    Some(text.trim().to_string()).filter(|text| !text.is_empty())
}

pub fn set_text(name: &str, value: &str) {
    let Some(file) = file(name) else { return };
    let done = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, value));
    if let Err(e) = done {
        eprintln!("cannot save the setting {name}: {e}");
    }
}

/// A choice that is a number.
pub fn number(name: &str) -> Option<f32> {
    text(name)?.parse().ok()
}

pub fn set_number(name: &str, value: f32) {
    set_text(name, &value.to_string());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_old_window_stored() {
        let path = std::env::temp_dir().join(format!("omamusic-old-{}.localstorage", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(old_choices(&path).is_empty());

        let storage = Connection::open(&path).unwrap();
        storage.execute("CREATE TABLE ItemTable (key TEXT UNIQUE, value BLOB)", []).unwrap();
        for (key, value) in [("lyrics-offline", "true"), ("discover-view", "list")] {
            let utf16: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
            storage.execute("INSERT INTO ItemTable VALUES (?1, ?2)", (key, utf16)).unwrap();
        }
        assert_eq!(old_choices(&path), [(LYRICS_OFFLINE, true)]);
        std::fs::remove_file(&path).unwrap();
    }
}
