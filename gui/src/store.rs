//! What the daemon says, kept in one place for every page, and the way to talk back.

use std::sync::Arc;

use gpui_kit::*;
use omamusic_protocol::{Command, Library, PlayerState, Response};

use crate::daemon::{self, Update};

pub enum Changed {
    /// The player's state, including downloads and imports.
    Player,
    /// Folders, tracks or playlists.
    Library,
}

#[derive(Default)]
pub struct Store {
    pub state: PlayerState,
    pub library: Arc<Library>,
    pub connected: bool,
    /// Why the last command was refused, or a warning it came with.
    notice: Option<String>,
    /// The daemon's playback problem the listener has dismissed.
    dismissed: Option<String>,
    library_rev: Option<u64>,
}

impl EventEmitter<Changed> for Store {}

impl Store {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (updates, received) = async_channel::unbounded();
        std::thread::spawn(move || daemon::follow(updates));
        cx.spawn(async move |this, cx| {
            while let Ok(update) = received.recv().await {
                if this.update(cx, |this, cx| this.apply(update, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self::default()
    }

    fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::Quit => return cx.quit(),
            Update::Gone => {
                // A restarted daemon counts revisions from scratch.
                self.connected = false;
                self.library_rev = None;
                self.state = PlayerState::default();
            }
            Update::State(mut state) => {
                if state.queue.is_empty() && state.queue_rev == self.state.queue_rev {
                    state.queue = std::mem::take(&mut self.state.queue);
                }
                if self.library_rev != Some(state.library_rev) {
                    self.library_rev = Some(state.library_rev);
                    self.load_library(cx);
                }
                self.connected = true;
                self.state = *state;
            }
        }
        cx.emit(Changed::Player);
        cx.notify();
    }

    /// Says it all again, for a window that opened after it was first said.
    pub fn announce(&mut self, cx: &mut Context<Self>) {
        cx.emit(Changed::Library);
        cx.emit(Changed::Player);
    }

    fn load_library(&mut self, cx: &mut Context<Self>) {
        let reply = self.ask(Command::Library, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| match reply {
                Ok(response) => {
                    if let Some(library) = response.library {
                        this.library = Arc::new(library);
                        cx.emit(Changed::Library);
                        cx.notify();
                    }
                }
                Err(problem) => this.report(problem, cx),
            });
        })
        .detach();
    }

    /// Sends a command whose reply the caller wants to read.
    pub fn ask(&self, command: Command, cx: &App) -> Task<Result<Response, String>> {
        cx.background_executor().spawn(async move { daemon::request(&command) })
    }

    pub fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        let reply = self.ask(command, cx);
        cx.spawn(async move |this, cx| {
            let notice = match reply.await {
                Ok(response) => response.message,
                Err(problem) => Some(problem),
            };
            let _ = this.update(cx, |this, cx| {
                this.notice = notice;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn report(&mut self, problem: String, cx: &mut Context<Self>) {
        self.notice = Some(problem);
        cx.notify();
    }

    /// What to tell the listener, if anything.
    pub fn message(&self) -> Option<String> {
        let error = || self.state.error.clone().filter(|error| self.dismissed.as_ref() != Some(error));
        self.notice.clone().or_else(error)
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.notice.take().is_none() {
            self.dismissed = self.state.error.clone();
        }
        cx.notify();
    }
}

/// Sends a command from a button or menu that only holds the store.
pub fn send(store: &Entity<Store>, command: Command, cx: &mut App) {
    store.update(cx, |store, cx| store.send(command, cx));
}
