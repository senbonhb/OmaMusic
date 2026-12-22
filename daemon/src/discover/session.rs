//! Stays signed in while the switch is on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use omamusic_protocol::DownloadState;
use soulseek_rs::{Client, PeerAddress, SessionLoss};

use super::account::{self, Network, Saved};
use super::downloads::saved_root;
use super::share::{announce, share_dir, shared_listing};
use super::{Discover, SEARCH_WINDOW, State, results};

const TICK: Duration = Duration::from_millis(500);

impl Discover {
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
    pub(super) fn session(&self, generation: u64) {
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
}
