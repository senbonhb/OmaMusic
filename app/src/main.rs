//! Main window. All playback and library work happens in `omamusicd`; this
//! relays commands to its socket and its state back to the webview.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod daemon;

use std::io::{BufRead, BufReader};

use omamusic_protocol::{Command, PlayerState, Response};
use tauri::{AppHandle, Manager, State, WindowEvent};

use daemon::{Latest, connect, follow, request};

const DAEMON_FLAG: &str = "--daemon";

#[tauri::command(async)]
fn send(command: Command) -> Result<Response, String> {
    if command == Command::Subscribe {
        return Err("already subscribed".into());
    }
    let mut stream = connect()?;
    request(&mut stream, &command)?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(|e| e.to_string())?;
    serde_json::from_str(&reply).map_err(|e| format!("bad reply from the audio daemon: {e}"))
}

#[tauri::command]
fn state(latest: State<Latest>) -> Option<PlayerState> {
    latest.0.lock().unwrap().clone()
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn main() {
    if cfg!(debug_assertions) && std::env::args().nth(1).as_deref() == Some(DAEMON_FLAG) {
        if let Err(e) = omamusicd::run() {
            eprintln!("omamusicd: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    tauri::Builder::default()
        // Must come first: a second launch (tray "Open") just reveals the window.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_dialog::init())
        .manage(Latest::default())
        .invoke_handler(tauri::generate_handler![send, state])
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || follow(handle));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("could not start OmaMusic");
}
