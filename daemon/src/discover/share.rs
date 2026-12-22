//! The shared folder: the only thing other users can see.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use soulseek_rs::Client;

use super::Discover;
use crate::library::music_dir;

/// The only folder other users can see.
pub fn share_dir() -> Result<PathBuf> {
    Ok(music_dir()?.join("OmaMusic Shared"))
}

impl Discover {
    /// Copies a FLAC from the library into the shared folder.
    pub fn share(&self, track: u64) -> Result<String> {
        let track = self.library.tracks_by_id(&[track])?.pop().context("no such track")?;
        if track.codec != "flac" {
            bail!("only FLAC files are shared");
        }
        let source = Path::new(&track.path);
        let name = source.file_name().context("no file name")?;
        let folder = share_dir()?;
        std::fs::create_dir_all(&folder)?;
        let size = std::fs::metadata(source)?.len();
        let target = free_path(&folder, &name.to_string_lossy(), size);
        if !target.exists() {
            std::fs::copy(source, &target).with_context(|| format!("cannot copy {}", track.title))?;
        }
        if let Some(client) = self.lock().client.clone() {
            announce(&client);
        }
        Ok(format!("{} is now shared", track.title))
    }
}

pub(super) fn announce(client: &Client) {
    if let Ok(folder) = share_dir()
        && let Err(e) = client.set_shared_directories(vec![folder.to_string_lossy().into_owned()])
    {
        eprintln!("soulseek: {e}");
    }
}

/// Changes when the files in the shared folder do.
pub(super) fn shared_listing() -> Vec<(PathBuf, u64)> {
    let mut files = Vec::new();
    let mut folders: Vec<PathBuf> = share_dir().into_iter().collect();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => folders.push(entry.path()),
                Ok(meta) if meta.is_file() => files.push((entry.path(), meta.len())),
                _ => {}
            }
        }
    }
    files.sort();
    files
}

/// `name` in `folder`, numbered if a different file already has that name.
pub(super) fn free_path(folder: &Path, name: &str, size: u64) -> PathBuf {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut path = folder.join(name);
    let mut number = 2;
    while std::fs::metadata(&path).is_ok_and(|m| m.len() != size) {
        path = folder.join(format!("{stem} ({number}).{extension}"));
        number += 1;
    }
    path
}
