//! Desktop integration: media keys and the tray icon.

mod mpris;
mod tray;

use crate::audio::engine::Handle;

pub fn start(engine: Handle) {
    tray::start(engine.clone());
    std::thread::spawn(move || {
        if let Err(e) = async_io::block_on(mpris::run(engine)) {
            eprintln!("MPRIS unavailable: {e}");
        }
    });
}

/// Shows the main window; the app itself ignores a second launch beyond that.
fn open_window() {
    // Inside an AppImage the window only runs when started through the image.
    let image = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from);
    let sibling = std::env::current_exe().ok().map(|exe| omamusic_protocol::sibling(&exe, "omamusic"));
    let program = image.or(sibling).filter(|p| p.is_file()).unwrap_or_else(|| "omamusic".into());
    match std::process::Command::new(&program).spawn() {
        // Reap it so closed windows do not linger as zombies.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("cannot open {}: {e}", program.display()),
    }
}
