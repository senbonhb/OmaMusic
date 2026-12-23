//! One window per listener. A second launch asks the first to show itself, so closing the
//! window can leave the program ready, as the old one does.

use async_channel::Receiver;
use omamusic_protocol::socket::{Listener, Stream};

/// Says on `Receiver` each time another launch asks for the window. `None` when one is
/// already running: it has been asked, and this program should end.
pub fn claim() -> Option<Receiver<()>> {
    let (asked, asks) = async_channel::unbounded();
    let Some(path) = omamusic_protocol::socket_path().map(|path| path.with_extension("window.sock")) else {
        return Some(asks);
    };
    if Stream::connect(&path).is_ok() {
        return None;
    }
    // Left behind by a program that did not end cleanly.
    let _ = std::fs::remove_file(&path);
    match Listener::bind(&path) {
        Ok(listener) => drop(std::thread::spawn(move || {
            for _ in listener.incoming().flatten() {
                if asked.send_blocking(()).is_err() {
                    break;
                }
            }
        })),
        Err(e) => eprintln!("a second launch will open another window: {e}"),
    }
    Some(asks)
}
