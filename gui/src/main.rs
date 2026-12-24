//! The OmaMusic window: a gpui-kit client of `omamusicd`.

extern crate gpui_kit as gpui;

mod art;
mod backdrop;
mod charts;
mod collections;
mod daemon;
mod discover;
mod filters;
mod folders;
mod grid;
mod instance;
mod intro;
mod library;
mod listening;
mod lyrics;
mod mixes;
mod motion;
mod now_playing;
mod player_bar;
mod quality;
mod queue;
mod settings;
mod shell;
mod songs;
mod store;
mod theme;
mod track_list;
mod transfer;
mod widgets;
mod youtube;

use gpui_kit::*;

fn main() {
    if std::env::args().nth(1).as_deref() == Some(daemon::DAEMON_FLAG) {
        if let Err(e) = omamusicd::run() {
            eprintln!("omamusicd: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    let Some(asks) = instance::claim() else { return };
    settings::import_old();
    let app = application().with_assets(gpui_kit::assets::AllAssets);
    // Closing the window keeps the program, so it can show again; the tray's Quit ends it.
    app.with_quit_mode(QuitMode::Explicit).run(move |cx| {
        theme::prepare(cx);
        gpui_kit::init(cx);
        theme::apply(cx);
        grid::load(cx);
        shell::bind_keys(cx);
        let store = cx.new(store::Store::new);
        open_window(&store, cx);
        cx.spawn(async move |cx| {
            while asks.recv().await.is_ok() {
                cx.update(|cx| match cx.windows().first() {
                    Some(window) => {
                        let _ = window.update(cx, |_, window, _| window.activate_window());
                    }
                    None => open_window(&store, cx),
                });
            }
        })
        .detach();
    });
}

fn open_window(store: &Entity<store::Store>, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1100.), px(720.)), cx)),
        window_min_size: Some(size(px(720.), px(480.))),
        titlebar: Some(TitlebarOptions { title: Some("OmaMusic".into()), ..Default::default() }),
        // The desktop entry's name, which is how a panel finds the icon.
        app_id: Some("omamusic".into()),
        ..Default::default()
    };
    let store = store.clone();
    let window = gpui_kit::open_window(options, cx, move |window, cx| {
        let shell = cx.new(|cx| shell::Shell::new(&store, window, cx));
        // The pages are new: tell them what is already known.
        store.update(cx, |store, cx| store.announce(cx));
        shell
    });
    // Without a window there is nothing to close, and staying would make every later launch
    // hand over to a program that shows nothing.
    cx.spawn(async move |cx| {
        if let Err(e) = window.await {
            eprintln!("OmaMusic could not open its window: {e:#}\nIt needs a working Vulkan driver.");
            cx.update(|cx| cx.quit());
            std::process::exit(1);
        }
    })
    .detach();
}
