//! The window: sidebar and page above the player bar, and the daemon's state.

use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::sidebar::{Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, TitleBar, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, PlaybackState};

use crate::collections::{CollectionPage, Source};
use crate::discover::DiscoverPage;
use crate::folders::FoldersPage;
use crate::grid;
use crate::intro;
use crate::library::LibraryPage;
use crate::listening::ListeningPage;
use crate::motion;
use crate::now_playing::{Close, NowPlaying};
use crate::quality::QualityPage;
use crate::queue::QueuePage;
use crate::store::{self, Changed, Store};
use crate::transfer;
use crate::widgets::display;

actions!(
    omamusic,
    [
        Toggle,
        Previous,
        Next,
        SeekBack,
        SeekForward,
        PlaySelected,
        RemoveSelected,
        Search,
        Back,
        Quit,
        LargerCards,
        SmallerCards,
        UsualCards
    ]
);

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
        KeyBinding::new("ctrl-q", Quit, Some(CONTEXT)),
        KeyBinding::new("ctrl-=", LargerCards, Some(CONTEXT)),
        KeyBinding::new("ctrl-+", LargerCards, Some(CONTEXT)),
        KeyBinding::new("ctrl--", SmallerCards, Some(CONTEXT)),
        KeyBinding::new("ctrl-0", UsualCards, Some(CONTEXT)),
        KeyBinding::new("enter", PlaySelected, Some("DataTable")),
        KeyBinding::new("delete", RemoveSelected, Some("DataTable")),
    ]);
    let pages = ["ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9"];
    cx.bind_keys(pages.into_iter().enumerate().map(|(at, keys)| KeyBinding::new(keys, OpenPage(at), Some(CONTEXT))));
}

/// The page a closed window was on.
#[derive(Default)]
struct LastPage(usize);
impl Global for LastPage {}

/// The opening has played: once for each run of the program.
struct Opened;
impl Global for Opened {}

/// The opening wall, while it is on screen.
struct Intro {
    since: Instant,
    leaving: bool,
    focus: FocusHandle,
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
    Listening,
    Quality,
}

const PAGES: [(Page, &str, IconName); 9] = [
    (Page::Library, "Library", IconName::Music),
    (Page::Albums, "Albums", IconName::DiscAlbum),
    (Page::Artists, "Artists", IconName::MicVocal),
    (Page::Playlists, "Playlists", IconName::ListMusic),
    (Page::Queue, "Queue", IconName::ListPlus),
    (Page::Discover, "Discover", IconName::Compass),
    (Page::Folders, "Folders", IconName::Folder),
    (Page::Listening, "Your listening", IconName::ChartNoAxesColumn),
    (Page::Quality, "Quality check", IconName::ShieldCheck),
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
    listening: Entity<ListeningPage>,
    quality: Entity<QualityPage>,
    now_playing: Entity<NowPlaying>,
    /// Now Playing covers the pages, which keep their place underneath.
    now_open: bool,
    /// Now Playing is on its way out, and the pages are under it already.
    now_leaving: bool,
    /// Now Playing has arrived, so the pages need not be drawn.
    covered: bool,
    /// Counts openings and closings, to start each one's motion.
    now_turn: usize,
    /// Counts changes of page.
    turn: usize,
    intro: Option<Intro>,
    pub(crate) seek: Entity<SliderState>,
    pub(crate) volume: Entity<SliderState>,
    /// The seek thumb follows the pointer, not the audio, while it is held.
    pub(crate) dragging: bool,
    /// The list of output devices is showing.
    pub(crate) outputs_open: bool,
    /// Position and song the seek slider was last set from.
    sought: (u64, Option<String>),
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = store.clone();
        let library = cx.new(|cx| LibraryPage::new(&store, SIDEBAR, window, cx));
        let mut collection =
            |source, cx: &mut Context<Self>| cx.new(|cx| CollectionPage::new(source, &store, SIDEBAR, window, cx));
        let albums = collection(Source::Albums, cx);
        let artists = collection(Source::Artists, cx);
        let playlists = collection(Source::Playlists, cx);
        let queue = cx.new(|cx| QueuePage::new(&store, SIDEBAR, window, cx));
        let discover = cx.new(|cx| DiscoverPage::new(&store, SIDEBAR, window, cx));
        let folders = cx.new(|cx| FoldersPage::new(&store, window, cx));
        let listening = cx.new(|cx| ListeningPage::new(&store, SIDEBAR, window, cx));
        let quality = cx.new(|cx| QualityPage::new(&store, cx));
        let now_playing = cx.new(|cx| NowPlaying::new(&store, window, cx));
        let seek = cx.new(|_| SliderState::new().min(0.).max(1.));
        let volume = cx.new(|_| SliderState::new().min(0.).max(100.));

        let subscriptions = vec![
            // Without focus no key does anything: a button that goes away must not take it.
            cx.on_focus_lost(window, |this: &mut Self, window, cx| this.take_focus(window, cx)),
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&store, window, |this: &mut Self, _, event, window, cx| match event {
                Changed::Player => this.set_sliders(window, cx),
                Changed::ShowQuality(_) => this.open(Page::Quality, window, cx),
                Changed::Library => {}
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

        let intro = (!cx.has_global::<Opened>() && !cx.reduce_motion()).then(|| {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(intro::END).await;
                let _ = this.update_in(cx, |this, window, cx| this.end_intro(window, cx));
            })
            .detach();
            Intro { since: Instant::now(), leaving: false, focus: cx.focus_handle() }
        });
        cx.set_global(Opened);

        let page = PAGES[cx.default_global::<LastPage>().0].0;
        let mut this = Self {
            store,
            page,
            library,
            albums,
            artists,
            playlists,
            queue,
            discover,
            folders,
            listening,
            quality,
            now_playing,
            now_open: false,
            now_leaving: false,
            covered: false,
            now_turn: 0,
            turn: 0,
            intro,
            seek,
            volume,
            dragging: false,
            outputs_open: false,
            sought: (0, None),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        match page {
            Page::Listening => this.listening.update(cx, |listening, cx| listening.load(cx)),
            Page::Quality => this.quality.update(cx, |quality, cx| quality.load(cx)),
            Page::Discover => this.discover.update(cx, |discover, cx| discover.refresh(cx)),
            _ => {}
        }
        // The page has the keys from the start, so arrows and Enter work without a click.
        match &this.intro {
            Some(intro) => intro.focus.clone().focus(window, cx),
            None => this.take_focus(window, cx),
        }
        this
    }

    /// The wall starts to fade, whether it has finished or was skipped.
    fn end_intro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(intro) = self.intro.as_mut().filter(|intro| !intro.leaving) else { return };
        intro.leaving = true;
        self.take_focus(window, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(intro::LEAVE).await;
            let _ = this.update(cx, |this, cx| {
                this.intro = None;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn set_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.store.read(cx).state;
        let track = state.track.as_ref();
        let duration = track.and_then(|track| track.duration_ms).unwrap_or(0);
        let now = (state.position_ms, track.map(|track| track.path.clone()));
        let volume = (state.volume * 100.).round();
        // A disabled slider never hears the pointer come up.
        if state.state == PlaybackState::Stopped {
            self.dragging = false;
        }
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
        if self.page != page {
            self.turn += 1;
        }
        self.page = page;
        let at = PAGES.iter().position(|entry| entry.0 == page).unwrap_or_default();
        cx.set_global(LastPage(at));
        match page {
            Page::Listening => self.listening.update(cx, |listening, cx| listening.load(cx)),
            Page::Quality => self.quality.update(cx, |quality, cx| quality.load(cx)),
            Page::Discover => self.discover.update(cx, |discover, cx| discover.refresh(cx)),
            _ => {}
        }
        self.close_now_playing(cx);
        self.take_focus(window, cx);
        cx.notify();
    }

    /// Whether the focused thing is a page or the window, not a control that Space would press.
    /// Ends the audio service too, which then tells every window to close.
    fn quit(&mut self, cx: &mut Context<Self>) {
        if self.store.read(cx).connected {
            self.send(Command::Quit, cx);
        } else {
            cx.quit();
        }
    }

    fn space_is_free(&self, window: &Window, cx: &App) -> bool {
        let Some(focused) = window.focused(cx) else { return true };
        let page = match self.page {
            Page::Library => self.library.focus_handle(cx),
            Page::Albums => self.albums.focus_handle(cx),
            Page::Artists => self.artists.focus_handle(cx),
            Page::Playlists => self.playlists.focus_handle(cx),
            Page::Queue => self.queue.focus_handle(cx),
            Page::Discover => self.discover.focus_handle(cx),
            Page::Folders => self.folders.focus_handle(cx),
            Page::Listening => self.listening.focus_handle(cx),
            Page::Quality => self.quality.focus_handle(cx),
        };
        focused == self.focus || focused == page || focused == self.now_playing.focus_handle(cx)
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
                Page::Listening => self.listening.focus_handle(cx),
                Page::Quality => self.quality.focus_handle(cx),
            }
        };
        focus.focus(window, cx);
    }

    fn close_now_playing(&mut self, cx: &mut Context<Self>) {
        if !self.now_open {
            return;
        }
        self.now_open = false;
        self.covered = false;
        self.now_leaving = true;
        self.after_layer(cx, |this, cx| {
            this.now_leaving = false;
            this.now_playing.update(cx, |now, cx| now.set_open(false, cx));
        });
    }

    /// Runs `then` once Now Playing has finished moving, unless it has turned round since.
    fn after_layer(&mut self, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        self.now_turn += 1;
        let turn = self.now_turn;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::LAYER).await;
            let _ = this.update(cx, |this, cx| {
                if this.now_turn == turn {
                    then(this, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_now_playing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.now_open {
            return;
        }
        self.now_open = true;
        self.now_leaving = false;
        self.after_layer(cx, |this, _| this.covered = true);
        self.now_playing.update(cx, |now, cx| now.set_open(true, cx));
        self.take_focus(window, cx);
        cx.notify();
    }

    /// Goes to the search field of this page, or of the Library where there is none.
    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open(self.page, window, cx);
        match self.page {
            Page::Albums => self.albums.update(cx, |page, cx| page.show_grid(cx)),
            Page::Artists => self.artists.update(cx, |page, cx| page.show_grid(cx)),
            _ => {}
        }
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
            .header(display().px_2().text_lg().child("OmaMusic"))
            .child(SidebarGroup::new("Music").child(SidebarMenu::new().children(items)))
            .footer(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(div().px_2().text_xs().text_color(cx.theme().muted_foreground).child(if scanning {
                        "Scanning…"
                    } else {
                        ""
                    }))
                    // Closing the window keeps the music playing, and not every desktop has a tray.
                    .child(
                        Button::new("quit")
                            .ghost()
                            .small()
                            .icon(IconName::Power)
                            .label("Quit OmaMusic")
                            .tooltip("Stop the music and close (Ctrl+Q)")
                            .on_click(cx.listener(|this, _, _, cx| this.quit(cx))),
                    ),
            )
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
        let color = if store.is_good_news() { cx.theme().muted_foreground } else { cx.theme().danger };
        Some(
            line.text_color(color).child(div().min_w_0().child(message)).child(
                Button::new("dismiss")
                    .ghost()
                    .small()
                    .label("Dismiss")
                    .on_click(move |_, _, cx| target.update(cx, |store, cx| store.dismiss(cx))),
            ),
        )
    }
}

impl Shell {
    /// The pages, with Now Playing over them when it is open.
    fn middle(&mut self, cx: &mut Context<Self>) -> Div {
        let under = (!(self.now_open && self.covered)).then(|| {
            let page = match self.page {
                Page::Library => self.library.clone().into_any_element(),
                Page::Albums => self.albums.clone().into_any_element(),
                Page::Artists => self.artists.clone().into_any_element(),
                Page::Playlists => self.playlists.clone().into_any_element(),
                Page::Queue => self.queue.clone().into_any_element(),
                Page::Discover => self.discover.clone().into_any_element(),
                Page::Folders => self.folders.clone().into_any_element(),
                Page::Listening => self.listening.clone().into_any_element(),
                Page::Quality => self.quality.clone().into_any_element(),
            };
            h_flex()
                .size_full()
                .items_stretch()
                .child(self.sidebar(cx))
                .child(div().flex_1().min_w_0().overflow_hidden().child(motion::page(("page", self.turn), page)))
        });
        let over = (self.now_open || self.now_leaving).then(|| {
            let closing = !self.now_open;
            let animation = Animation::new(motion::LAYER).with_easing(ease_out_quint());
            div().absolute().top_0().left_0().size_full().occlude().child(self.now_playing.clone()).with_animation(
                ("now", self.now_turn),
                animation,
                move |layer, t| {
                    // Once it has arrived the count moves on only when it closes.
                    let t = if closing { 1. - t } else { t };
                    layer.top(px(32. * (1. - t))).opacity(t)
                },
            )
        });
        div().flex_1().min_h_0().relative().overflow_hidden().children(under).children(over)
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wall = self.intro.as_ref().map(|intro| {
            let since = intro.since;
            let paint = move |area, _, window: &mut Window, _: &mut App| intro::paint(area, since.elapsed(), window);
            (intro.leaving, intro.focus.clone(), canvas(|_, _, _| (), paint).size_full())
        });
        let wall = match wall {
            // Only the wall, so no key or click reaches what is behind it.
            Some((false, focus, wall)) => {
                window.request_animation_frame();
                return div()
                    .id("intro")
                    .size_full()
                    .track_focus(&focus)
                    .on_key_down(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.end_intro(window, cx);
                    }))
                    .on_click(cx.listener(|this, _, window, cx| this.end_intro(window, cx)))
                    .child(wall)
                    .into_any_element();
            }
            Some((true, _, wall)) => {
                let fade = Animation::new(intro::LEAVE).with_easing(ease_out_quint());
                let over = div().absolute().top_0().left_0().size_full().child(wall);
                Some(over.with_animation("intro-leaving", fade, |over, t| over.opacity(1. - t)))
            }
            None => None,
        };
        let notice = self.notice(cx).map(|notice| motion::appear("notice", notice));

        let dropping = cx.theme().muted;

        v_flex()
            .id("shell")
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            // Songs, folders and playlists dropped anywhere on the window.
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(dropping))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| transfer::open(&this.store, paths.paths(), cx)))
            .on_action(cx.listener(|this, _: &Toggle, window, cx| {
                if this.space_is_free(window, cx) {
                    this.send(Command::Toggle, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.send(Command::Prev, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.send(Command::Next, cx)))
            .on_action(cx.listener(|this, _: &SeekBack, _, cx| this.seek_by(false, cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| this.seek_by(true, cx)))
            .on_action(cx.listener(|this, _: &Search, window, cx| this.search(window, cx)))
            .on_action(cx.listener(|this, _: &Quit, _, cx| this.quit(cx)))
            .on_action(|_: &LargerCards, _, cx| grid::resize(1., cx))
            .on_action(|_: &SmallerCards, _, cx| grid::resize(-1., cx))
            .on_action(|_: &UsualCards, _, cx| grid::reset_size(cx))
            .on_action(cx.listener(|this, &OpenPage(at): &OpenPage, window, cx| this.open(PAGES[at].0, window, cx)))
            // Some desktops, GNOME among them, leave the title bar to the program.
            .children(matches!(window.window_decorations(), Decorations::Client { .. }).then(TitleBar::new))
            .children(notice)
            .child(self.middle(cx))
            .child(self.bar(window, cx))
            .children(wall)
            .into_any_element()
    }
}
