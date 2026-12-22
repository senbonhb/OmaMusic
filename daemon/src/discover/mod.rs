//! FLAC from Soulseek, a peer-to-peer network. While the switch is on, this
//! stays signed in, searches and downloads, and lets other users download what
//! is in the shared folder, and only that.

mod account;
mod downloads;
mod results;
mod session;
mod share;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use omamusic_protocol::{DiscoverStatus, Folder};
use soulseek_rs::Client;

use crate::library::Library;
use account::Saved;
use downloads::Job;
use results::Hits;
pub use share::share_dir;

/// Users keep answering a search for a while.
const SEARCH_WINDOW: Duration = Duration::from_secs(15);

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
}
