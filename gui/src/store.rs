//! What the daemon says, kept in one place for every page, and the way to talk back.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use omamusic_protocol::{Command, Library, OutputDevice, PlayerState, Response};

use crate::daemon::{self, Update};

/// The library is read at most this often: a scan changes it many times a second.
const RELOAD_WAIT: Duration = Duration::from_secs(1);

pub enum Changed {
    /// The player's state, including downloads and imports.
    Player,
    /// Folders, tracks or playlists.
    Library,
    /// A quality check was asked for: of one song, or of several.
    ShowQuality(Option<u64>),
}

#[derive(Default)]
pub struct Store {
    pub state: PlayerState,
    pub library: Arc<Library>,
    pub connected: bool,
    /// The output devices, once asked for.
    pub devices: Option<Vec<OutputDevice>>,
    /// Why the last command was refused, or a warning it came with.
    notice: Option<String>,
    /// The notice reports something that went well.
    good_news: bool,
    /// The daemon's playback problem the listener has dismissed.
    dismissed: Option<String>,
    library_rev: Option<u64>,
    /// The library is being read, and has changed again since.
    loading: bool,
    stale: bool,
    /// Playlist edits not yet answered, and a count that moves with each one.
    editing: usize,
    edits: u64,
    /// The newest volume still to be sent, while an older one is on its way.
    volume: Option<f32>,
    volume_busy: bool,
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
        if self.loading {
            self.stale = true;
            return;
        }
        (self.loading, self.stale) = (true, false);
        let edits = self.edits;
        let reply = self.ask(Command::Library, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| match reply {
                Ok(response) => {
                    let Some(library) = response.library else { return };
                    // One read while a playlist was being edited would undo the edit on screen.
                    if this.editing == 0 && this.edits == edits {
                        this.library = Arc::new(library);
                        cx.emit(Changed::Library);
                        cx.notify();
                    } else {
                        this.stale = true;
                    }
                }
                Err(problem) => {
                    // Forgotten, so the next word from the daemon asks again.
                    this.library_rev = None;
                    this.report(problem, cx);
                }
            });
            cx.background_executor().timer(RELOAD_WAIT).await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                if this.stale {
                    this.load_library(cx);
                }
            });
        })
        .detach();
    }

    /// Sends a command whose reply the caller wants to read.
    pub fn ask(&self, command: Command, cx: &App) -> Task<Result<Response, String>> {
        cx.background_executor().spawn(async move { daemon::request(&command) })
    }

    /// Shows a playlist edit at once. Each edit sends the whole list, so the next one has to
    /// start from this one and not from what the daemon last sent.
    fn apply_edit(&mut self, command: &Command, cx: &mut Context<Self>) -> bool {
        match command {
            Command::SetPlaylist { id, track_ids } => {
                let lists = &mut Arc::make_mut(&mut self.library).playlists;
                if let Some(list) = lists.iter_mut().find(|list| list.id == *id) {
                    list.track_ids.clone_from(track_ids);
                }
            }
            Command::DeletePlaylist { id } => {
                Arc::make_mut(&mut self.library).playlists.retain(|list| list.id != *id);
            }
            _ => return false,
        }
        cx.emit(Changed::Library);
        cx.notify();
        true
    }

    pub fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        if let Command::SetVolume { volume } = command {
            self.volume = Some(volume);
            return self.send_volume(cx);
        }
        let edit = self.apply_edit(&command, cx);
        self.editing += usize::from(edit);
        let reply = cx.background_executor().spawn(async move { daemon::tell(&command) });
        cx.spawn(async move |this, cx| {
            let notice = reply.await.unwrap_or_else(Some);
            let _ = this.update(cx, |this, cx| {
                if edit {
                    this.editing -= 1;
                    this.edits += 1;
                    // Whether it was taken or refused, show what the daemon now holds.
                    this.load_library(cx);
                }
                this.notice = notice;
                this.good_news = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// One volume change at a time: a drag makes them faster than they can be answered.
    fn send_volume(&mut self, cx: &mut Context<Self>) {
        if self.volume_busy {
            return;
        }
        let Some(volume) = self.volume.take() else { return };
        self.volume_busy = true;
        let reply = cx.background_executor().spawn(async move { daemon::tell(&Command::SetVolume { volume }) });
        cx.spawn(async move |this, cx| {
            let notice = reply.await.unwrap_or_else(Some);
            let _ = this.update(cx, |this, cx| {
                this.volume_busy = false;
                this.notice = notice;
                this.send_volume(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks again which output devices there are: they come and go.
    pub fn find_devices(&mut self, cx: &mut Context<Self>) {
        let reply = self.ask(Command::Devices, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| match reply {
                Ok(response) => {
                    this.devices = Some(response.devices.unwrap_or_default());
                    cx.notify();
                }
                Err(problem) => this.report(problem, cx),
            });
        })
        .detach();
    }

    /// Hands files and folders over, and says what came of it.
    pub fn open(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let reply = self.ask(Command::Open { paths }, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                (this.notice, this.good_news) = match reply {
                    Ok(response) => (response.message, response.ok),
                    Err(problem) => (Some(problem), false),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Starts a check and brings its page up.
    pub fn check_quality(&mut self, ids: Vec<u64>, again: bool, cx: &mut Context<Self>) {
        let one = match ids.as_slice() {
            [id] => Some(*id),
            _ => None,
        };
        let reply = self.ask(Command::CheckQuality { ids, again }, cx);
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| match reply {
                Ok(response) if response.ok => {
                    if response.message.is_some() {
                        (this.notice, this.good_news) = (response.message, true);
                        cx.notify();
                    }
                    cx.emit(Changed::ShowQuality(one));
                }
                Ok(response) => {
                    if let Some(problem) = response.message {
                        this.report(problem, cx);
                    }
                }
                Err(problem) => this.report(problem, cx),
            });
        })
        .detach();
    }

    pub fn is_good_news(&self) -> bool {
        self.notice.is_some() && self.good_news
    }

    pub fn report(&mut self, problem: String, cx: &mut Context<Self>) {
        self.notice = Some(problem);
        self.good_news = false;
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
