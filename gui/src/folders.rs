//! The Folders page: where the music is, and saving songs from a link into it.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use omamusic_protocol::{Command, ImportStatus};

use crate::store::{self, Store};
use crate::widgets::{ConfirmButton, count, header};

pub struct FoldersPage {
    store: Entity<Store>,
    url: Entity<InputState>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// An import's progress, or how the last one ended.
fn progress(status: &ImportStatus) -> String {
    let ImportStatus { running, name, done, total, failed, error, .. } = status;
    if *running {
        return if *total > 0 { format!("{name} · {done} of {total}") } else { "Reading the link…".into() };
    }
    if let Some(error) = error {
        return error.clone();
    }
    let saved = done.saturating_sub(failed.len() as u32);
    format!("{name}: {saved} of {total} {} in your library", if *total == 1 { "song" } else { "songs" })
}

impl FoldersPage {
    pub fn new(store: &Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url = cx.new(|cx| InputState::new(window, cx).placeholder("Paste a YouTube or Spotify link"));
        let subscriptions = vec![
            cx.observe(store, |_, _, cx| cx.notify()),
            cx.subscribe(&url, |this: &mut Self, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.import(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        Self { store: store.clone(), url, focus: cx.focus_handle(), _subscriptions: subscriptions }
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let url = self.url.read(cx).value().trim().to_string();
        let running = self.store.read(cx).state.import.as_ref().is_some_and(|import| import.running);
        if !url.is_empty() && !running {
            store::send(&self.store, Command::Import { url }, cx);
        }
    }

    /// Asks the system for a folder and adds it to the library.
    fn add_folder(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add a music folder".into()),
        });
        let store = self.store.clone();
        cx.spawn(async move |_, cx| {
            let answer = chosen.await;
            store.update(cx, |store, cx| match answer {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first() {
                        let path = path.to_string_lossy().into_owned();
                        store.send(Command::AddFolder { path }, cx);
                    }
                }
                Ok(Err(e)) => store.report(format!("cannot open the folder picker: {e}"), cx),
                // Cancelled.
                _ => {}
            });
        })
        .detach();
    }

    fn imports(&self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let status = self.store.read(cx).state.import.as_ref();
        let running = status.is_some_and(|status| status.running);
        let empty = self.url.read(cx).value().trim().is_empty();

        let form = h_flex().gap_2().child(div().flex_1().max_w(px(480.)).child(Input::new(&self.url))).child(
            Button::new("import")
                .outline()
                .icon(IconName::Download)
                .label("Import")
                .disabled(empty || running)
                .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
        );

        let report = status.map(|status| {
            let cancel = running.then(|| {
                let store = self.store.clone();
                Button::new("cancel-import")
                    .outline()
                    .label("Cancel")
                    .on_click(move |_, _, cx| store::send(&store, Command::CancelImport, cx))
            });
            let skipped = status.failed.iter().map(|line| div().child(format!("Skipped {line}")));
            v_flex()
                .gap_2()
                .text_sm()
                .text_color(muted)
                .child(h_flex().gap_2().child(progress(status)).children(cancel))
                .children(status.note.clone())
                .child(v_flex().id("skipped").max_h_32().overflow_y_scroll().children(skipped))
        });

        v_flex().gap_2().child(form).children(report).child(
            div()
                .text_xs()
                .text_color(muted)
                .child("Audio comes from YouTube as AAC, not lossless. Import only music you have the right to copy."),
        )
    }
}

impl Focusable for FoldersPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FoldersPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let library = store.library.clone();
        let scanning = store.state.scanning;
        let (muted, border) = (cx.theme().muted_foreground, cx.theme().border);

        let toolbar = h_flex()
            .gap_2()
            .child(
                Button::new("add-folder")
                    .primary()
                    .icon(IconName::FolderPlus)
                    .label("Add folder")
                    .on_click(cx.listener(|this, _, _, cx| this.add_folder(cx))),
            )
            .child({
                let store = self.store.clone();
                Button::new("rescan")
                    .outline()
                    .icon(IconName::RefreshCw)
                    .label(if scanning { "Scanning…" } else { "Rescan" })
                    .disabled(scanning)
                    .on_click(move |_, _, cx| store::send(&store, Command::Rescan, cx))
            })
            .child(div().text_sm().text_color(muted).child(count(library.tracks.len(), "track")));

        let folders = library.folders.iter().map(|path| {
            let (store, removed) = (self.store.clone(), path.clone());
            let id = ElementId::Name(format!("remove-{path}").into());
            h_flex()
                .justify_between()
                .gap_3()
                .py_2()
                .border_b_1()
                .border_color(border)
                .child(div().min_w_0().text_sm().child(path.clone()))
                .child(ConfirmButton::new(id, "Remove", move |cx| {
                    store::send(&store, Command::RemoveFolder { path: removed.clone() }, cx);
                }))
        });
        let none = library.folders.is_empty().then(|| {
            div()
                .text_sm()
                .text_color(muted)
                .child("No folders. Only FLAC, MP3, MP4, M4A, WAV, AIFF, Ogg Vorbis and Opus files are read.")
        });

        v_flex().size_full().min_w_0().track_focus(&self.focus).child(header("Folders")).child(
            v_flex()
                .id("folders")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_4()
                .pb_4()
                .gap_4()
                .child(toolbar)
                .child(self.imports(cx))
                .child(v_flex().children(folders).children(none)),
        )
    }
}
