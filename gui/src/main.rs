//! The 3.0 window: a gpui-kit client of `omamusicd`, see docs/ROADMAP.md.

extern crate gpui_kit as gpui;

mod collections;
mod daemon;
mod discover;
mod filters;
mod folders;
mod grid;
mod library;
mod lyrics;
mod now_playing;
mod player_bar;
mod queue;
mod settings;
mod shell;
mod songs;
mod store;
mod theme;
mod track_list;
mod widgets;

use gpui_kit::*;

fn main() {
    if cfg!(debug_assertions) && std::env::args().nth(1).as_deref() == Some(daemon::DAEMON_FLAG) {
        if let Err(e) = omamusicd::run() {
            eprintln!("omamusicd: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    application().with_assets(gpui_kit::assets::AllAssets).run(|cx| {
        gpui_kit::init(cx);
        theme::apply(cx);
        shell::bind_keys(cx);
        // Closing the window ends this program; the daemon goes on playing.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1100.), px(720.)), cx)),
            window_min_size: Some(size(px(720.), px(480.))),
            titlebar: Some(TitlebarOptions { title: Some("OmaMusic".into()), ..Default::default() }),
            app_id: Some("omamusic-trial".into()),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| shell::Shell::new(window, cx)))
            .detach_and_log_err(cx);
    });
}
