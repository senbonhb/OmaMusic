//! Tray icon whose menu is a small player. It uses the StatusNotifierItem
//! protocol, so it works on any desktop with a tray that speaks it.

use std::time::Duration;

use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use omamusic_protocol::{PlaybackState, PlayerState, QualityTag};

use super::open_window;
use crate::audio::engine::{Handle, Request};

/// The logo's pixel grid, scaled up without smoothing, as ARGB.
fn logo(scale: usize) -> ksni::Icon {
    let rows: Vec<&[u8]> = include_str!("../../../assets/logo.txt").lines().map(str::as_bytes).collect();
    let size = rows.len() * scale;
    let mut data = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let argb: u32 = match rows[y / scale][x / scale] {
                b'k' => 0xff0a0a0a,
                b'w' => 0xfff2f2f2,
                b'o' => 0xffff4d00,
                b'p' => 0xffff2e88,
                b'c' => 0xff19d3da,
                b'y' => 0xffffd400,
                _ => 0,
            };
            data.extend_from_slice(&argb.to_be_bytes());
        }
    }
    ksni::Icon { width: size as i32, height: size as i32, data }
}

const VOLUMES: [u8; 5] = [100, 75, 50, 25, 0];
const SEEK_STEP_MS: u64 = 10_000;

/// What the menu shows. The position is left out so an open menu is not rebuilt every second.
#[derive(Default, Clone, PartialEq)]
struct Now {
    playing: bool,
    title: String,
    /// Artist and album.
    by: String,
    /// Quality and length.
    detail: String,
    volume: f32,
    bit_perfect: bool,
}

impl Now {
    fn of(state: PlayerState) -> Self {
        let track = state.track.filter(|_| state.state != PlaybackState::Stopped);
        let by = track.as_ref().map(|t| join([t.artist.clone(), t.album.clone()]));
        let detail = track.as_ref().map(|t| {
            let quality = match t.quality_tag {
                QualityTag::Lossless => "Lossless",
                QualityTag::Compressed => "Compressed",
            };
            let length = t.duration_ms.map(|ms| format!("{}:{:02}", ms / 60_000, ms / 1000 % 60));
            join([Some(quality.to_string()), length])
        });
        Now {
            playing: state.state == PlaybackState::Playing,
            title: track.map(|t| t.title).unwrap_or_default(),
            by: by.unwrap_or_default(),
            detail: detail.unwrap_or_default(),
            volume: state.volume,
            bit_perfect: state.bit_perfect,
        }
    }
}

fn join(parts: [Option<String>; 2]) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Menu labels treat `_` as a shortcut marker, and tags can be very long.
fn label(text: &str) -> String {
    const MAX: usize = 48;
    let mut short: String = text.chars().take(MAX).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if text.chars().count() > MAX {
        short.push('…');
    }
    short.replace('_', "__")
}

struct Tray {
    engine: Handle,
    now: Now,
}

impl Tray {
    fn send(&self, request: Request) {
        let _ = self.engine.call(request);
    }

    fn seek_by(&self, forward: bool) {
        if let Ok(state) = self.engine.call(Request::Status) {
            let position = state.position_ms;
            let target = if forward { position + SEEK_STEP_MS } else { position.saturating_sub(SEEK_STEP_MS) };
            self.send(Request::Seek(target));
        }
    }

    fn volume_menu(&self) -> MenuItem<Self> {
        let percent = self.now.volume * 100.0;
        let nearest = (0..VOLUMES.len())
            .min_by(|&a, &b| {
                (f32::from(VOLUMES[a]) - percent).abs().total_cmp(&(f32::from(VOLUMES[b]) - percent).abs())
            })
            .unwrap_or(0);
        SubMenu {
            label: "Volume".into(),
            icon_name: "audio-volume-high".into(),
            // Bit-perfect output bypasses software volume.
            enabled: !self.now.bit_perfect,
            submenu: vec![
                RadioGroup {
                    selected: nearest,
                    select: Box::new(|t: &mut Tray, i| t.send(Request::Volume(f32::from(VOLUMES[i]) / 100.0))),
                    options: VOLUMES.map(|v| RadioItem { label: format!("{v}%"), ..Default::default() }).into(),
                }
                .into(),
            ],
            ..Default::default()
        }
        .into()
    }
}

fn item(text: &str, icon: &str, enabled: bool, action: fn(&mut Tray)) -> MenuItem<Tray> {
    StandardItem {
        label: text.into(),
        icon_name: icon.into(),
        enabled,
        activate: Box::new(action),
        ..Default::default()
    }
    .into()
}

/// A line of text that cannot be clicked.
fn info(text: &str) -> MenuItem<Tray> {
    StandardItem { label: label(text), enabled: false, ..Default::default() }.into()
}

impl ksni::Tray for Tray {
    /// A left click drops the menu down, like a right click.
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "omamusic".into()
    }

    fn title(&self) -> String {
        "OmaMusic".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [1, 2].into_iter().map(logo).collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        // Hosts may render markup in tooltips.
        let title = self.now.title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        ksni::ToolTip { title: "OmaMusic".into(), description: title, ..Default::default() }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let now = &self.now;
        let loaded = !now.title.is_empty();
        let mut menu = vec![info(if loaded { &now.title } else { "Nothing playing" })];
        menu.extend([&now.by, &now.detail].into_iter().filter(|line| !line.is_empty()).map(|line| info(line)));

        let (play, icon) =
            if now.playing { ("Pause", "media-playback-pause") } else { ("Play", "media-playback-start") };
        menu.extend([
            MenuItem::Separator,
            item(play, icon, true, |t| t.send(Request::Toggle)),
            item("Next", "media-skip-forward", loaded, |t| t.send(Request::Next)),
            item("Previous", "media-skip-backward", loaded, |t| t.send(Request::Prev)),
            item("Forward 10 s", "media-seek-forward", loaded, |t| t.seek_by(true)),
            item("Back 10 s", "media-seek-backward", loaded, |t| t.seek_by(false)),
            MenuItem::Separator,
            self.volume_menu(),
            CheckmarkItem {
                label: "Bit-perfect".into(),
                checked: now.bit_perfect,
                activate: Box::new(|t: &mut Tray| t.send(Request::BitPerfect(!t.now.bit_perfect))),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            item("Open OmaMusic", "multimedia-player", true, |_| open_window()),
            item("Quit OmaMusic", "application-exit", true, |t| {
                // Silence at once; the process takes a moment to close its clients.
                t.send(Request::Shutdown);
                crate::server::ipc::quit();
            }),
        ]);
        menu
    }
}

pub(super) fn start(engine: Handle) {
    let tray = Tray { engine: engine.clone(), now: Now::default() };
    let handle = match tray.assume_sni_available(true).spawn() {
        Ok(handle) => handle,
        Err(e) => return eprintln!("tray unavailable: {e}"),
    };
    std::thread::spawn(move || {
        let mut shown = Now::default();
        while let Ok(state) = engine.call(Request::Status) {
            let now = Now::of(state);
            if now != shown {
                shown = now.clone();
                handle.update(|tray| tray.now = now);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_literal_and_bounded() {
        assert_eq!(label("a_b\nc"), "a__b c");
        assert_eq!(label(&"é".repeat(60)), format!("{}…", "é".repeat(48)));
    }
}
