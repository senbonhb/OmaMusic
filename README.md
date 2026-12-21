```
   ___              __  __           _
  / _ \ _ __  __ _ |  \/  |_  _  ___(_) __
 | (_) | '  \/ _` || |\/| | || |(_-<| |/ _|
  \___/|_|_|_\__,_||_|  |_|\_,_|/__/|_|\__|   ♫  local · lossless · yours
```

A music player for **Omarchy** (Arch Linux), for people who keep their own music
files and want them played untouched. Plays `.flac`, `.mp3` and `.mp4`. No accounts,
no streaming, no network services.

- Native sample rate output, with a bit-perfect option
- Albums, artists, playlists, queue and video
- Tray player menu on any desktop, Omarchy bar dropdown, media keys
- `omamusicctl` for scripting

## Run

Prebuilt x86_64 binaries are in [`bin/`](bin):

```bash
sudo pacman -S --needed webkit2gtk-4.1 gtk3 libpipewire alsa-lib dbus
./bin/omamusic
```

Keep the three files in `bin/` together: the app starts `omamusicd` from its own folder.

## Install

```bash
git clone https://github.com/senbonhb/OmaMusic.git
cd OmaMusic/packaging/arch && makepkg -si      # system package
```

or, for the current user only (no sudo, needs [mise](https://mise.jdx.dev)):

```bash
./scripts/install.sh                           # installs to ~/.local
```

The app reads `~/Music`; add more under **Folders**. The package's install message
shows how to add the bar dropdown and enable native sample rates.

## Use

```
Space  play/pause      ← →  seek 5s      Ctrl+← →  previous/next
/      search          Esc  close/clear  Enter     play row
```

Closing the window keeps the music playing. **Quit OmaMusic** (tray menu or bar dropdown)
stops everything, as does `omamusicctl quit`.

Click the tray icon for the player menu: track details, play controls, seek, volume and
bit-perfect. It needs a tray that supports StatusNotifierItem: KDE Plasma, Waybar and most
others do; GNOME needs the AppIndicator extension. On distributions other than Arch,
build from source, since the files in `bin/` are linked against Arch libraries.

```bash
omamusicctl play song.flac      # replace the queue and play
omamusicctl enqueue *.flac      # add to the queue
omamusicctl toggle              # also: pause, stop, next, prev
omamusicctl seek 90             # seconds
omamusicctl volume 70           # 0-100
omamusicctl bit-perfect on      # or off
omamusicctl status              # add --json for scripts
omamusicctl watch               # print every change
omamusicctl library             # list indexed tracks
omamusicctl rescan
omamusicctl quit
```

For video, install the GStreamer plugins:

```bash
sudo pacman -S gst-plugins-good gst-plugins-bad gst-libav gst-plugin-dav1d
```

## Develop

Needs Rust 1.92+, Node.js, `clang`, `pkgconf`, `ffmpeg` (tests) and the libraries above.

```bash
cargo run                            # the app (quit an installed OmaMusic first)
cargo test                           # unit and integration tests, silent
cargo clippy --all-targets           # lints
cargo fmt --all                      # formatting
node scripts/test-plugin-model.mjs   # bar plugin parser test
./scripts/build-binaries.sh          # refresh bin/
python3 scripts/make-logo.py         # regenerate icons (needs librsvg)
```

`cargo run` builds the UI only if it has not been built. When editing the UI, use
`npm run tauri dev` in `apps/desktop/` for live reload.

## Layout

```
crates/
  protocol/          messages shared by the daemon and its clients
  omamusicd/src/
    audio/           decoding, output, playback engine
    library/         database, folder scanning, tags, playlists
    server/          command socket, video stream
    desktop/         tray icon, media keys
    bin/             omamusicctl
apps/desktop/        window: src-tauri/ (Rust shell), src/ (React UI)
omarchy-plugin/      bar dropdown (QML)
packaging/           Arch package, PipeWire sample rate config
scripts/             build, install, icons, test media
vendor/              patched cpal, see vendor/README.md
```

The daemon does all playback and library work. The window, the bar dropdown and
`omamusicctl` are clients of its socket.

| Language | Where | Why |
| --- | --- | --- |
| Rust | `crates/`, `src-tauri/` | audio, library, IPC, desktop integration |
| TypeScript, HTML, CSS | `apps/desktop/src/` | the window's interface, rendered by Tauri's webview |
| QML, JavaScript | `omarchy-plugin/` | Omarchy's bar only loads QML plugins |

## License

[MIT](LICENSE). The patched `cpal` in `vendor/` keeps its own license.
