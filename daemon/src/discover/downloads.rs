//! Fetches files, follows each transfer and files away what arrives.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use anyhow::{Context, Result, bail};
use omamusic_protocol::{Download, DownloadState};
use soulseek_rs::DownloadStatus;

use super::Discover;
use super::results::{Hit, safe_name};
use super::share::free_path;
use crate::audio::probe::probe;
use crate::library::Library;
use crate::paths::music_dir;

const MAX_ACTIVE: usize = 200;

pub(super) fn saved_root() -> Result<PathBuf> {
    Ok(music_dir()?.join("OmaMusic"))
}

pub(super) struct Job {
    pub shown: Download,
    pub hit: Hit,
    pub staging: PathBuf,
    /// Present while the transfer is under way.
    pub transfer: Option<Receiver<DownloadStatus>>,
}

impl Discover {
    pub fn download(&self, ids: &[u64]) -> Result<()> {
        let root = saved_root()?;
        let mut state = self.lock();
        let client = Self::ready(&state)?;
        for id in ids {
            let Some(hit) = state.hits.by_id.get(id).cloned() else { continue };
            let active = state.jobs.iter().filter(|j| j.transfer.is_some()).count();
            if active >= MAX_ACTIVE {
                bail!("too many downloads at once");
            }
            let same = |j: &Job| j.hit.user == hit.user && j.hit.path == hit.path;
            if state.jobs.iter().any(|j| same(j) && j.transfer.is_some()) {
                continue;
            }
            state.jobs.retain(|j| !same(j));
            state.next_id += 1;
            let number = state.next_id;
            let staging = root.join(".partial").join(number.to_string());
            std::fs::create_dir_all(&staging)?;
            let (_, transfer) = client.download(
                hit.path.clone(),
                hit.user.clone(),
                hit.size,
                staging.to_string_lossy().into_owned(),
            )?;
            let name = hit.path.rsplit(['\\', '/']).next().unwrap_or_default().to_string();
            let shown =
                Download { id: number, name, done: 0, size: hit.size, state: DownloadState::Queued, note: None };
            state.jobs.push(Job { shown, hit, staging, transfer: Some(transfer) });
        }
        Ok(())
    }

    pub fn cancel(&self, id: u64) {
        let mut state = self.lock();
        let Some(index) = state.jobs.iter().position(|j| j.shown.id == id) else { return };
        let job = state.jobs.remove(index);
        if job.transfer.is_some() {
            if let Some(client) = &state.client {
                let _ = client.cancel_download(&job.hit.user, &job.hit.path);
            }
            let _ = std::fs::remove_dir_all(&job.staging);
        }
    }

    /// Follows the transfers, and files away the ones that have arrived.
    pub(super) fn advance(&self, generation: u64) {
        let mut arrived = Vec::new();
        {
            let mut state = self.lock();
            if state.generation != generation {
                return;
            }
            for job in &mut state.jobs {
                let Some(transfer) = &job.transfer else { continue };
                let failure = loop {
                    match transfer.try_recv() {
                        Ok(DownloadStatus::Queued | DownloadStatus::Paused { .. }) => {}
                        Ok(DownloadStatus::InProgress { bytes_downloaded, .. }) => {
                            job.shown.state = DownloadState::Downloading;
                            job.shown.done = bytes_downloaded;
                        }
                        Ok(DownloadStatus::Completed) => {
                            arrived.push((job.shown.id, job.staging.clone(), job.hit.folder.clone()));
                            job.transfer = None;
                            break None;
                        }
                        Ok(DownloadStatus::Failed(reason)) => {
                            break Some(reason.unwrap_or_else(|| "the download failed".into()));
                        }
                        Ok(DownloadStatus::TimedOut) => break Some("the user did not answer".into()),
                        Ok(DownloadStatus::Cancelled) => break Some("cancelled".into()),
                        Err(TryRecvError::Empty) => break None,
                        Err(TryRecvError::Disconnected) => break Some("the transfer was dropped".into()),
                    }
                };
                if let Some(reason) = failure {
                    job.transfer = None;
                    job.shown.state = DownloadState::Failed;
                    job.shown.note = Some(reason);
                    let _ = std::fs::remove_dir_all(&job.staging);
                }
            }
        }
        for (id, staging, folder) in arrived {
            let outcome = saved_root().and_then(|root| keep(&self.library, &root, &staging, &folder));
            let _ = std::fs::remove_dir_all(&staging);
            if let Some(job) = self.lock().jobs.iter_mut().find(|j| j.shown.id == id) {
                match outcome {
                    Ok(()) => {
                        job.shown.state = DownloadState::Done;
                        job.shown.done = job.shown.size;
                    }
                    Err(e) => {
                        job.shown.state = DownloadState::Failed;
                        job.shown.note = Some(format!("{e:#}"));
                    }
                }
            }
        }
    }
}

/// Moves a finished download into the library, if it really is FLAC.
fn keep(library: &Library, root: &Path, staging: &Path, folder: &str) -> Result<()> {
    let file = std::fs::read_dir(staging)?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_none_or(|e| e != "part"))
        .context("nothing was saved")?;
    if probe(&file).context("not a playable file")?.codec != "flac" {
        bail!("not really a FLAC file");
    }
    let target = root.join(safe_name(folder));
    std::fs::create_dir_all(&target)?;
    let name = file.file_name().context("no file name")?.to_string_lossy();
    let path = free_path(&target, &name, std::fs::metadata(&file)?.len());
    if !path.exists() {
        std::fs::rename(&file, &path)?;
    }
    library.ensure_covered(&root.canonicalize()?)?;
    library.index(&path.canonicalize()?)?;
    Ok(())
}
