//! The window: sidebar and page above the player bar, and the daemon's state.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::sidebar::{Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState};

use crate::collections::{CollectionPage, Source};
use crate::discover::DiscoverPage;
use crate::folders::FoldersPage;
use crate::library::LibraryPage;
use crate::now_playing::{Close, NowPlaying};
use crate::queue::QueuePage;
use crate::store::{self, Changed, Store};

actions!(omamusic, [Toggle, Previous, Next, SeekBack, SeekForward, PlaySelected, RemoveSelected, Search, Back]);

/// Opens the page at this place in the sidebar.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = omamusic, no_json)]
struct OpenPage(usize);

const CONTEXT: &str = "Shell";
/// Marks sliders and tab rows, which the arrow keys belong to.
pub const ARROWS: &str = "Arrows";
const SEEK_STEP_MS: u64 = 5_000;
const SIDEBAR: Pixels = px(200.);

pub fn bind_keys(cx: &mut App) {
    // Typing in a field keeps these keys to itself. They are bound for the table
    // too: its own left and right would otherwise take them.
    for context in ["Shell && !Input", "DataTable"] {
        cx.bind_keys([
            KeyBinding::new("space", Toggle, Some(context)),
            KeyBinding::new("ctrl-left", Previous, Some(context)),
            KeyBinding::new("ctrl-right", Next, Some(context)),
            KeyBinding::new("escape", Back, Some(context)),
            KeyBinding::new("/", Search, Some(context)),
        ]);
    }
    // A control that uses the arrows itself keeps them.
    for context in ["Shell && !Input && !Arrows", "DataTable"] {
        cx.bind_keys([
            KeyBinding::new("left", SeekBack, Some(context)),
            KeyBinding::new("right", SeekForward, Some(context)),
        ]);
    }
    cx.bind_keys([
        KeyBinding::new("ctrl-f", Search, Some(CONTEXT)),
        KeyBinding::new("enter", PlaySelected, Some("DataTable")),
        KeyBinding::new("delete", RemoveSelected, Some("DataTable")),
    ]);
    let pages = ["ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7"];
    cx.bind_keys(pages.into_iter().enumerate().map(|(at, keys)| KeyBinding::new(keys, OpenPage(at), Some(CONTEXT))));
}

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
    pub(crate) store: Entity<Store>,
    page: Page,
    library: Entity<LibraryPage>,
    albums: Entity<CollectionPage>,
    artists: Entity<CollectionPage>,
    playlists: Entity<CollectionPage>,
    queue: Entity<QueuePage>,
    discover: Entity<DiscoverPage>,
    folders: Entity<FoldersPage>,
    now_playing: Entity<NowPlaying>,
    /// Now Playing covers the pages, which keep their place underneath.
    now_open: bool,
    pub(crate) seek: Entity<SliderState>,
    pub(crate) volume: Entity<SliderState>,
    /// The seek thumb follows the pointer, not the audio, while it is held.
    pub(crate) dragging: bool,
    /// Position and song the seek slider was last set from.
    sought: (u64, Option<String>),
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = cx.new(Store::new);
        let library = cx.new(|cx| LibraryPage::new(&store, SIDEBAR, window, cx));
        let mut collection =
            |source, cx: &mut Context<Self>| cx.new(|cx| CollectionPage::new(source, &store, SIDEBAR, window, cx));
        let albums = collection(Source::Albums, cx);
        let artists = collection(Source::Artists, cx);
        let playlists = collection(Source::Playlists, cx);
        let queue = cx.new(|cx| QueuePage::new(&store, SIDEBAR, window, cx));
        let discover = cx.new(|cx| DiscoverPage::new(&store, SIDEBAR, window, cx));
        let folders = cx.new(|cx| FoldersPage::new(&store, window, cx));
        let now_playing = cx.new(|cx| NowPlaying::new(&store, window, cx));
        let seek = cx.new(|_| SliderState::new().min(0.).max(1.));
        let volume = cx.new(|_| SliderState::new().min(0.).max(100.));

        let subscriptions = vec![
            // Without focus no key does anything: a button that goes away must not take it.
            cx.on_focus_lost(window, |this: &mut Self, window, cx| this.take_focus(window, cx)),
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&store, window, |this: &mut Self, _, event, window, cx| {
                if matches!(event, Changed::Player) {
                    this.set_sliders(window, cx);
                }
            }),
            cx.subscribe_in(&now_playing, window, |this: &mut Self, _, Close, window, cx| {
                this.open(this.page, window, cx);
            }),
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

        // The table has the keys from the start, so arrows and Enter work without a click.
        library.focus_handle(cx).focus(window, cx);
        Self {
            store,
            page: Page::Library,
            library,
            albums,
            artists,
            playlists,
            queue,
            discover,
            folders,
            now_playing,
            now_open: false,
            seek,
            volume,
            dragging: false,
            sought: (0, None),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn set_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        let track = state.track.as_ref();
        let duration = track.and_then(|track| track.duration_ms).unwrap_or(0);
        let now = (state.position_ms, track.map(|track| track.path.clone()));
        let volume = (state.volume * 100.).round();
        if now != self.sought && !self.dragging {
            let position = now.0 as f32 / 1000.;
            self.sought = now;
            self.seek.update(cx, |slider, cx| {
                slider.set_max((duration as f32 / 1000.).max(1.), window, cx);
                slider.set_value(position, window, cx);
            });
        }
        self.volume.update(cx, |slider, cx| slider.set_value(volume, window, cx));
    }

    pub(crate) fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        store::send(&self.store, command, cx);
    }

    fn seek_by(&mut self, forward: bool, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        if state.state == PlaybackState::Stopped {
            return;
        }
        let position = state.position_ms;
        let position_ms = if forward { position + SEEK_STEP_MS } else { position.saturating_sub(SEEK_STEP_MS) };
        self.send(Command::Seek { position_ms }, cx);
    }

    fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.now_open = false;
        self.now_playing.update(cx, |now, cx| now.set_open(false, cx));
        self.take_focus(window, cx);
        cx.notify();
    }

    /// Gives the keyboard to whatever is in front.
    fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = if self.now_open {
            self.now_playing.focus_handle(cx)
        } else {
            match self.page {
                Page::Library => self.library.focus_handle(cx),
                Page::Albums => self.albums.focus_handle(cx),
                Page::Artists => self.artists.focus_handle(cx),
                Page::Playlists => self.playlists.focus_handle(cx),
                Page::Queue => self.queue.focus_handle(cx),
                Page::Discover => self.discover.focus_handle(cx),
                Page::Folders => self.folders.focus_handle(cx),
            }
        };
        focus.focus(window, cx);
    }

    pub(crate) fn open_now_playing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.now_open = true;
        self.now_playing.update(cx, |now, cx| now.set_open(true, cx));
        self.take_focus(window, cx);
        cx.notify();
    }

    /// Goes to the search field of this page, or of the Library where there is none.
    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open(self.page, window, cx);
        let here = match self.page {
            Page::Library => self.library.read(cx).search_handle(cx),
            Page::Albums => self.albums.read(cx).search_handle(cx),
            Page::Artists => self.artists.read(cx).search_handle(cx),
            _ => None,
        };
        let field = here.or_else(|| {
            self.open(Page::Library, window, cx);
            self.library.read(cx).search_handle(cx)
        });
        if let Some(field) = field {
            field.focus(window, cx);
        }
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
        let scanning = self.store.read(cx).state.scanning;
        Sidebar::new("sidebar")
            .w(SIDEBAR)
            .header(div().px_2().font_weight(FontWeight::BOLD).child("OmaMusic"))
            .child(SidebarGroup::new("Music").child(SidebarMenu::new().children(items)))
            .footer(div().px_2().text_xs().text_color(cx.theme().muted_foreground).child(if scanning {
                "Scanning…"
            } else {
                ""
            }))
    }

    /// A warning or a refusal, until dismissed.
    fn notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let store = self.store.read(cx);
        let line = h_flex().flex_none().justify_between().gap_3().px_3().py_1().text_sm();
        if !store.connected {
            return Some(line.text_color(cx.theme().danger).child("Connecting to the audio daemon…"));
        }
        let message = store.message()?;
        let target = self.store.clone();
        Some(
            line.text_color(cx.theme().danger).child(div().min_w_0().child(message)).child(
                Button::new("dismiss")
                    .ghost()
                    .small()
                    .label("Dismiss")
                    .on_click(move |_, _, cx| target.update(cx, |store, cx| store.dismiss(cx))),
            ),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Library => self.library.clone().into_any_element(),
            Page::Albums => self.albums.clone().into_any_element(),
            Page::Artists => self.artists.clone().into_any_element(),
            Page::Playlists => self.playlists.clone().into_any_element(),
            Page::Queue => self.queue.clone().into_any_element(),
            Page::Discover => self.discover.clone().into_any_element(),
            Page::Folders => self.folders.clone().into_any_element(),
        };
        let middle = if self.now_open {
            div().flex_1().min_h_0().child(self.now_playing.clone())
        } else {
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(self.sidebar(cx))
                .child(div().flex_1().min_w_0().child(page))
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
            .children(self.notice(cx))
            .child(middle)
            .child(self.bar(cx))
    }
}
