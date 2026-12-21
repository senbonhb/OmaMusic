//! FLAC from Soulseek, a peer-to-peer network. While the switch is on, this
//! stays signed in, searches and downloads, and lets other users download what
//! is in the shared folder, and only that.

mod account;
mod results;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use omamusic_protocol::{DiscoverStatus, Download, DownloadState, Folder};
use soulseek_rs::{Client, DownloadStatus, PeerAddress, SessionLoss};

use crate::audio::probe::probe;
use crate::import::downloads_root;
use crate::library::Library;
use account::{Network, Saved};
use results::{Hit, Hits, safe_name};

const TICK: Duration = Duration::from_millis(500);
/// Users keep answering a search for a while.
const SEARCH_WINDOW: Duration = Duration::from_secs(15);
const MAX_ACTIVE: usize = 200;

fn saved_root() -> Result<PathBuf> {
    Ok(downloads_root()?.join("OmaMusic"))
}

/// The only folder other users can see.
pub fn share_dir() -> Result<PathBuf> {
    Ok(downloads_root()?.join("OmaMusic Shared"))
}

struct Job {
    shown: Download,
    hit: Hit,
    staging: PathBuf,
    /// Present while the transfer is under way.
    transfer: Option<Receiver<DownloadStatus>>,
}

#[derive(Default)]
struct State {
    on: bool,
    /// Outdates the running session when the switch is flipped.
    generation: u64,
    client: Option<Arc<Client>>,
    username: String,
    error: Option<String>,
    search: Option<(String, Instant)>,
    folders: Vec<Folder>,
    hits: Hits,
    results_rev: u64,
    jobs: Vec<Job>,
    next_id: u64,
}

#[derive(Clone)]
pub struct Discover {
    library: Library,
    state: Arc<Mutex<State>>,
}

impl Discover {
    /// Signs straight in if the switch was left on.
    pub fn new(library: Library) -> Self {
        let discover = Discover { library, state: Arc::default() };
        if account::path().is_ok_and(|path| account::load(&path).enabled)
            && let Err(e) = discover.set_enabled(true)
        {
            eprintln!("soulseek: {e:#}");
        }
        discover
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn status(&self) -> Option<DiscoverStatus> {
        let state = self.lock();
        state.on.then(|| DiscoverStatus {
            ready: state.client.is_some(),
            username: state.username.clone(),
            error: state.error.clone(),
            searching: state.search.as_ref().is_some_and(|(_, since)| since.elapsed() < SEARCH_WINDOW),
            results_rev: state.results_rev,
            downloads: state.jobs.iter().map(|job| job.shown.clone()).collect(),
            shared_files: state.client.as_ref().map_or(0, |c| c.shared_counts().1),
            shared_folder: share_dir().map(|d| d.display().to_string()).unwrap_or_default(),
        })
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<()> {
        let path = account::path()?;
        let mut state = self.lock();
        if state.on == enabled {
            return Ok(());
        }
        let saved = account::load(&path);
        account::save(&path, &Saved { enabled, ..saved })?;
        state.on = enabled;
        state.generation += 1;
        state.error = None;
        if enabled {
            std::fs::create_dir_all(share_dir()?)?;
            let (discover, generation) = (self.clone(), state.generation);
            std::thread::spawn(move || discover.session(generation));
        } else {
            if let Some(client) = state.client.take() {
                for job in state.jobs.iter().filter(|j| j.transfer.is_some()) {
                    let _ = client.cancel_download(&job.hit.user, &job.hit.path);
                    let _ = std::fs::remove_dir_all(&job.staging);
                }
            }
            state.jobs.clear();
            state.search = None;
            state.folders.clear();
            state.hits = Hits::default();
            state.results_rev += 1;
        }
        Ok(())
    }

    fn ready(state: &State) -> Result<Arc<Client>> {
        state.client.clone().context("not connected to Soulseek yet")
    }

    pub fn search(&self, query: &str) -> Result<()> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            bail!("nothing to search for");
        }
        // The word narrows the answers to folders that say what they hold.
        let term = if query.contains("flac") { query } else { format!("{query} flac") };
        let mut state = self.lock();
        let client = Self::ready(&state)?;
        if let Some((old, _)) = state.search.take() {
            let _ = client.forget_search(&old);
        }
        // Returns at once; the session collects the answers as they come.
        client.search_with_cancel(&term, Duration::ZERO, None)?;
        state.search = Some((term, Instant::now()));
        state.folders.clear();
        state.hits = Hits::default();
        state.results_rev += 1;
        Ok(())
    }

    pub fn results(&self) -> Vec<Folder> {
        self.lock().folders.clone()
    }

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

    fn current(&self, generation: u64) -> bool {
        self.lock().generation == generation
    }

    /// Waits unless the switch is flipped first.
    fn pause(&self, generation: u64, time: Duration) -> bool {
        let until = Instant::now() + time;
        while Instant::now() < until && self.current(generation) {
            std::thread::sleep(TICK);
        }
        self.current(generation)
    }

    fn connect(&self) -> Result<Client> {
        let path = account::path()?;
        let server = match std::env::var("OMAMUSIC_SOULSEEK_SERVER") {
            // Lets tests stand in for the real server.
            Ok(address) => {
                let (host, port) = address.rsplit_once(':').context("server needs host:port")?;
                PeerAddress::new(host.into(), port.parse()?)
            }
            Err(_) => soulseek_rs::ClientSettings::default().server_address,
        };
        let network = Network { server, listen_port: 2234, shared: share_dir()? };
        let (client, credentials) = account::sign_in(&network, account::load(&path).credentials)?;
        self.lock().username = credentials.username.clone();
        let enabled = account::load(&path).enabled;
        account::save(&path, &Saved { enabled, credentials: Some(credentials) })?;
        Ok(client)
    }

    /// Stays signed in until the switch is flipped.
    fn session(&self, generation: u64) {
        // Left behind if the last run ended mid-download.
        if let Ok(root) = saved_root() {
            let _ = std::fs::remove_dir_all(root.join(".partial"));
        }
        let mut retry = Duration::from_secs(5);
        while self.current(generation) {
            let client = match self.connect() {
                Ok(client) => Arc::new(client),
                Err(e) => {
                    self.lock().error = Some(format!("{e:#}"));
                    if !self.pause(generation, retry) {
                        return;
                    }
                    retry = (retry * 2).min(Duration::from_secs(300));
                    continue;
                }
            };
            retry = Duration::from_secs(5);
            {
                let mut state = self.lock();
                if state.generation != generation {
                    return;
                }
                state.client = Some(client.clone());
                state.error = None;
            }
            let loss = self.serve(generation, &client);
            let mut state = self.lock();
            if state.generation != generation {
                return;
            }
            state.client = None;
            state.search = None;
            for job in state.jobs.iter_mut().filter(|j| j.transfer.is_some()) {
                job.transfer = None;
                job.shown.state = DownloadState::Failed;
                job.shown.note = Some("the connection dropped".into());
            }
            if let Some(loss) = loss {
                state.error = Some(loss.to_string());
                // Signing in again would only push the other one off in turn.
                if loss == SessionLoss::Displaced {
                    return;
                }
            }
        }
    }

    /// Runs one signed-in session; returns why it was lost.
    fn serve(&self, generation: u64, client: &Client) -> Option<SessionLoss> {
        let mut listing = shared_listing();
        let mut ticks = 0;
        while self.current(generation) {
            if let Some(loss) = client.session_loss() {
                return Some(loss);
            }
            ticks += 1;
            // Files put in the shared folder by hand are offered too.
            if ticks % 20 == 0 {
                let now = shared_listing();
                if now != listing {
                    listing = now;
                    announce(client);
                }
            }
            self.collect(generation, client);
            self.advance(generation);
            std::thread::sleep(TICK);
        }
        None
    }

    fn collect(&self, generation: u64, client: &Client) {
        let Some((term, since)) = self.lock().search.clone() else { return };
        if since.elapsed() > SEARCH_WINDOW + TICK * 2 {
            return;
        }
        let answers = client.get_search_results(&term);
        let mut state = self.lock();
        // Another search may have started meanwhile.
        if state.generation != generation || state.search.as_ref().is_none_or(|(now, _)| *now != term) {
            return;
        }
        let State { hits, next_id, .. } = &mut *state;
        let folders = results::group(&answers, hits, next_id);
        if folders != state.folders {
            state.folders = folders;
            state.results_rev += 1;
        }
    }

    /// Follows the transfers, and files away the ones that have arrived.
    fn advance(&self, generation: u64) {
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

fn announce(client: &Client) {
    if let Ok(folder) = share_dir()
        && let Err(e) = client.set_shared_directories(vec![folder.to_string_lossy().into_owned()])
    {
        eprintln!("soulseek: {e}");
    }
}

/// Changes when the files in the shared folder do.
fn shared_listing() -> Vec<(PathBuf, u64)> {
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
fn free_path(folder: &Path, name: &str, size: u64) -> PathBuf {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut path = folder.join(name);
    let mut number = 2;
    while std::fs::metadata(&path).is_ok_and(|m| m.len() != size) {
        path = folder.join(format!("{stem} ({number}).{extension}"));
        number += 1;
    }
    path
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
