//! Bringing playlists over from other players: by picking a file, or from a player whose
//! library is found on this computer. Dropping files on the window does the same.

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::*;

use crate::store::Store;

/// Where each player keeps its library, under the data folder.
const PLAYERS: [(&str, &str); 2] =
    [("Rhythmbox", "rhythmbox/rhythmdb.xml"), ("Strawberry", "strawberry/strawberry/strawberry.db")];

fn data_folder() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
}

pub fn open(store: &Entity<Store>, paths: &[PathBuf], cx: &mut App) {
    let paths: Vec<String> = paths.iter().filter_map(|path| path.to_str().map(String::from)).collect();
    if !paths.is_empty() {
        store.update(cx, |store, cx| store.open(paths, cx));
    }
}

fn pick(store: Entity<Store>, cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: true,
        prompt: Some("Import playlists".into()),
    });
    cx.spawn(async move |cx| {
        let answer = chosen.await;
        cx.update(|cx| match answer {
            Ok(Ok(Some(paths))) => open(&store, &paths, cx),
            Ok(Err(e)) => store.update(cx, |store, cx| store.report(format!("cannot open the file picker: {e}"), cx)),
            // Cancelled.
            _ => {}
        });
    })
    .detach();
}

/// The Import button of the Playlists page.
pub fn button(store: &Entity<Store>) -> impl IntoElement + use<> {
    let store = store.clone();
    Button::new("import-playlists")
        .outline()
        .icon(IconName::Download)
        .label("Import")
        .tooltip("Bring playlists from another player")
        .dropdown_menu(move |mut menu, _, _| {
            let target = store.clone();
            menu = menu.item(
                PopupMenuItem::new("Playlist or library file… (M3U, PLS, iTunes)")
                    .on_click(move |_, _, cx| pick(target.clone(), cx)),
            );
            for (name, file) in PLAYERS {
                let Some(path) = data_folder().map(|data| data.join(file)).filter(|path| Path::is_file(path)) else {
                    continue;
                };
                let target = store.clone();
                menu = menu.item(
                    PopupMenuItem::new(format!("From {name}"))
                        .on_click(move |_, _, cx| open(&target, std::slice::from_ref(&path), cx)),
                );
            }
            menu
        })
}
