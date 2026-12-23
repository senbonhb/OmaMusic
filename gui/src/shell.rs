//! The window: sidebar and page above the player bar, and the daemon's state.

use gpui_kit::assets::IconName;
use gpui_kit::component::sidebar::{Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState, PlayerState};

use crate::daemon::{self, Update};
use crate::library::LibraryPage;
use crate::queue::QueuePage;

actions!(omamusic, [Toggle, Previous, Next, SeekBack, SeekForward, PlaySelected, RemoveSelected, Search]);

/// Opens the page at this place in the sidebar.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = omamusic, no_json)]
struct OpenPage(usize);

const CONTEXT: &str = "Shell";
const SEEK_STEP_MS: u64 = 5_000;
const SIDEBAR: Pixels = px(200.);

pub fn bind_keys(cx: &mut App) {
    // Typing in the search field keeps these keys to itself. They are bound for the
    // table too: its own left and right would otherwise take them.
    for context in ["Shell && !Input", "DataTable"] {
        cx.bind_keys([
            KeyBinding::new("space", Toggle, Some(context)),
            KeyBinding::new("left", SeekBack, Some(context)),
            KeyBinding::new("right", SeekForward, Some(context)),
            KeyBinding::new("ctrl-left", Previous, Some(context)),
            KeyBinding::new("ctrl-right", Next, Some(context)),
            KeyBinding::new("enter", PlaySelected, Some(context)),
            KeyBinding::new("/", Search, Some(context)),
        ]);
    }
    cx.bind_keys([
        KeyBinding::new("ctrl-f", Search, Some(CONTEXT)),
        KeyBinding::new("delete", RemoveSelected, Some("DataTable")),
    ]);
    let pages = ["ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7"];
    cx.bind_keys(pages.into_iter().enumerate().map(|(at, keys)| KeyBinding::new(keys, OpenPage(at), Some(CONTEXT))));
}

/// Something a page wants the daemon to do.
pub struct Request(pub Command);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Library,
    Albums,
    Artists,
    Playlists,
    Queue,
    Discover,
    Folders,
}

const PAGES: [(Page, &str, IconName); 7] = [
    (Page::Library, "Library", IconName::Music),
    (Page::Albums, "Albums", IconName::DiscAlbum),
    (Page::Artists, "Artists", IconName::MicVocal),
    (Page::Playlists, "Playlists", IconName::ListMusic),
    (Page::Queue, "Queue", IconName::ListPlus),
    (Page::Discover, "Discover", IconName::Compass),
    (Page::Folders, "Folders", IconName::Folder),
];

pub struct Shell {
    pub(crate) state: PlayerState,
    connected: bool,
    /// The library revision the page shows.
    library_rev: Option<u64>,
    page: Page,
    library: Entity<LibraryPage>,
    queue: Entity<QueuePage>,
    pub(crate) seek: Entity<SliderState>,
    pub(crate) volume: Entity<SliderState>,
    /// The seek thumb follows the pointer, not the audio, while it is held.
    pub(crate) dragging: bool,
    problem: Option<String>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let library = cx.new(|cx| LibraryPage::new(SIDEBAR, window, cx));
        let queue = cx.new(|cx| QueuePage::new(SIDEBAR, window, cx));
        let seek = cx.new(|_| SliderState::new().min(0.).max(1.));
        let volume = cx.new(|_| SliderState::new().min(0.).max(100.));

        let subscriptions = vec![
            cx.subscribe(&library, |this: &mut Self, _, Request(command), cx| this.send(command.clone(), cx)),
            cx.subscribe(&queue, |this: &mut Self, _, Request(command), cx| this.send(command.clone(), cx)),
            cx.subscribe(&seek, |this: &mut Self, _, event, cx| match event {
                SliderEvent::Change(_) => {
                    this.dragging = true;
                    cx.notify();
                }
                SliderEvent::Release(value) => {
                    this.dragging = false;
                    this.send(Command::Seek { position_ms: (value.end() * 1000.) as u64 }, cx);
                }
            }),
            cx.subscribe(&volume, |this: &mut Self, _, event, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                this.send(Command::SetVolume { volume: value.end() / 100. }, cx);
            }),
        ];

        let (updates, received) = async_channel::unbounded();
        std::thread::spawn(move || daemon::follow(updates));
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(update) = received.recv().await {
                if this.update_in(cx, |this, window, cx| this.apply(update, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // The table has the keys from the start, so arrows and Enter work without a click.
        library.update(cx, |library, cx| library.focus_table(window, cx));
        Self {
            state: PlayerState::default(),
            connected: false,
            library_rev: None,
            page: Page::Library,
            library,
            queue,
            seek,
            volume,
            dragging: false,
            problem: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn apply(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Quit => cx.quit(),
            Update::Gone => {
                // A restarted daemon counts revisions from scratch.
                self.connected = false;
                self.library_rev = None;
                self.state = PlayerState::default();
                self.queue.update(cx, |queue, cx| queue.show(&self.state, cx));
            }
            Update::State(mut state) => {
                if state.queue.is_empty() && state.queue_rev == self.state.queue_rev {
                    state.queue = std::mem::take(&mut self.state.queue);
                }
                let path = |state: &PlayerState| state.track.as_ref().map(|track| track.path.clone());
                let moved = state.position_ms != self.state.position_ms || path(&state) != path(&self.state);
                let duration = state.track.as_ref().and_then(|track| track.duration_ms).unwrap_or(0);
                if moved && !self.dragging {
                    self.seek.update(cx, |slider, cx| {
                        slider.set_max((duration as f32 / 1000.).max(1.), window, cx);
                        slider.set_value(state.position_ms as f32 / 1000., window, cx);
                    });
                }
                self.volume.update(cx, |slider, cx| slider.set_value((state.volume * 100.).round(), window, cx));

                let current = state.track.as_ref().filter(|_| state.state != PlaybackState::Stopped);
                let playing = state.state == PlaybackState::Playing;
                self.library.update(cx, |library, cx| library.set_current(current, playing, cx));

                if self.library_rev != Some(state.library_rev) {
                    self.library_rev = Some(state.library_rev);
                    self.load_library(cx);
                }
                self.connected = true;
                self.state = *state;
                self.queue.update(cx, |queue, cx| queue.show(&self.state, cx));
            }
        }
        cx.notify();
    }

    fn load_library(&mut self, cx: &mut Context<Self>) {
        let reply = cx.background_executor().spawn(async { daemon::request(&Command::Library) });
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Ok(response) => {
                        if let Some(data) = response.library {
                            this.library.update(cx, |library, cx| library.set_library(data.tracks, cx));
                        }
                    }
                    Err(problem) => this.problem = Some(problem),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        let reply = cx.background_executor().spawn(async move { daemon::request(&command) });
        cx.spawn(async move |this, cx| {
            // A refusal carries its reason; success clears the last one.
            let problem = match reply.await {
                Ok(response) => response.message.filter(|_| !response.ok),
                Err(problem) => Some(problem),
            };
            let _ = this.update(cx, |this, cx| {
                this.problem = problem;
                cx.notify();
            });
        })
        .detach();
    }

    fn seek_by(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.state.state == PlaybackState::Stopped {
            return;
        }
        let position = self.state.position_ms;
        let position_ms = if forward { position + SEEK_STEP_MS } else { position.saturating_sub(SEEK_STEP_MS) };
        self.send(Command::Seek { position_ms }, cx);
    }

    fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        match page {
            Page::Library => self.library.update(cx, |library, cx| library.focus_table(window, cx)),
            Page::Queue => self.queue.update(cx, |queue, cx| queue.focus_table(window, cx)),
            // Keeps the player's keys working on a page with nothing to focus.
            _ => self.focus.focus(window, cx),
        }
        cx.notify();
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open(Page::Library, window, cx);
        self.library.update(cx, |library, cx| library.focus_search(window, cx));
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().link;
        let items = PAGES.map(|(page, label, icon)| {
            let icon = Icon::new(icon);
            SidebarMenuItem::new(label)
                .icon(if self.page == page { icon.text_color(accent) } else { icon })
                .active(self.page == page)
                .on_click(cx.listener(move |this, _, window, cx| this.open(page, window, cx)))
        });
        Sidebar::new("sidebar")
            .w(SIDEBAR)
            .header(div().px_2().font_weight(FontWeight::BOLD).child("OmaMusic"))
            .child(SidebarGroup::new("Music").child(SidebarMenu::new().children(items)))
            .footer(div().px_2().text_xs().text_color(cx.theme().muted_foreground).child(if self.state.scanning {
                "Scanning…"
            } else {
                ""
            }))
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self.problem.clone().or_else(|| self.state.error.clone());
        let status = if self.connected { problem } else { Some("Connecting to the audio daemon…".into()) };

        let page = match self.page {
            Page::Library => self.library.clone().into_any_element(),
            Page::Queue => self.queue.clone().into_any_element(),
            _ => h_flex()
                .size_full()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child("Not built yet. Use the current app for this.")
                .into_any_element(),
        };

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Toggle, _, cx| this.send(Command::Toggle, cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.send(Command::Prev, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.send(Command::Next, cx)))
            .on_action(cx.listener(|this, _: &SeekBack, _, cx| this.seek_by(false, cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| this.seek_by(true, cx)))
            .on_action(cx.listener(|this, _: &Search, window, cx| this.search(window, cx)))
            .on_action(cx.listener(|this, &OpenPage(at): &OpenPage, window, cx| this.open(PAGES[at].0, window, cx)))
            .on_action(cx.listener(|this, _: &PlaySelected, _, cx| match this.page {
                Page::Library => this.library.update(cx, |library, cx| library.play_selected(cx)),
                Page::Queue => this.queue.update(cx, |queue, cx| queue.play_selected(cx)),
                _ => {}
            }))
            .on_action(cx.listener(|this, _: &RemoveSelected, _, cx| {
                if this.page == Page::Queue {
                    this.queue.update(cx, |queue, cx| queue.remove_selected(cx));
                }
            }))
            .children(
                status.map(|status| {
                    div().flex_none().px_3().py_1().text_sm().text_color(cx.theme().danger).child(status)
                }),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.sidebar(cx))
                    .child(div().flex_1().min_w_0().child(page)),
            )
            .child(self.bar(cx))
    }
}
