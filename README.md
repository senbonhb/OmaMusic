```
   ___              __  __           _
  / _ \ _ __  __ _ |  \/  |_  _  ___(_) __
 | (_) | '  \/ _` || |\/| | || |(_-<| |/ _|
  \___/|_|_|_\__,_||_|  |_|\_,_|/__/|_|\__|   ♫  local · lossless · yours
```

A music player for **Omarchy** (Arch Linux), for people who keep their own music
files and want them played untouched. Plays `.flac`, `.mp3`, `.mp4` and `.m4a`. No
accounts and no streaming; the network is used only when you import or look up lyrics.

- Native sample rate output, with a bit-perfect option
- Albums, artists, playlists, queue and video
- Import YouTube or Spotify playlists as local files
- Synced lyrics in Now Playing, from your own `.lrc` files and tags or from [LRCLIB](https://lrclib.net)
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

## Lyrics

Press **Lyrics** in Now Playing. A `.lrc` file beside the song (`Song.flac`, `Song.lrc`) or
lyrics in its tags are used first. Otherwise, while **Search LRCLIB online** is ticked, the
song's title, artist, album and length are sent to lrclib.net, and the answer is kept for
offline use. LRCLIB is community-run and lyrics are copyrighted; they are for your own reading.

## Import from YouTube or Spotify

Under **Folders**, paste a link and press **Import**. Songs are saved to
`~/Music/YouTube/<name>/` or `~/Music/Spotify/<name>/`, and a playlist with the same name
and order appears in the sidebar. Importing the same link again fetches only new songs;
songs removed from the original leave the playlist but stay on disk.

```bash
sudo pacman -S yt-dlp ffmpeg nodejs
omamusicctl import 'https://www.youtube.com/playlist?list=...'
omamusicctl import 'https://open.spotify.com/playlist/...'
omamusicctl cancel-import
```

**Spotify** links (public playlist, album or song; no login) only supply the song list.
The audio comes from YouTube Music's official song results, and a result is taken only if
title, artist and version agree and the length is within 3 seconds. Everything else is
skipped and listed with the reason. Spotify shows only the first 100 songs of a long
list, and its page is not an official interface, so it may change.

**Audio** is AAC at about 128 kbps, as YouTube serves it. It is **not lossless**, and no
conversion can make it so. Downloading is against YouTube's terms of service; import only
music you have the right to copy. If imports start failing, update `yt-dlp`. At most 500
songs are taken from a YouTube playlist.

## Develop

Needs Rust 1.92+, Node.js, `clang`, `pkgconf`, `ffmpeg` (tests) and the libraries above.

```bash
cargo run                            # the app (quit an installed OmaMusic first)
cargo test                           # unit and integration tests, silent
cargo clippy --all-targets           # lints
cargo fmt --all                      # formatting
node scripts/test-plugin-model.mjs   # bar plugin parser test
node scripts/test-grouping.mjs       # how songs, albums and artists are grouped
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
    import/          YouTube and Spotify links, downloads through yt-dlp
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
