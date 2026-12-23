```
   ___              __  __           _
  / _ \ _ __  __ _ |  \/  |_  _  ___(_) __
 | (_) | '  \/ _` || |\/| | || |(_-<| |/ _|
  \___/|_|_|_\__,_||_|  |_|\_,_|/__/|_|\__|   ♫  local · lossless · yours
```

[![Rust](https://img.shields.io/badge/Rust-1.92%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Linux](https://img.shields.io/badge/platform-Linux-blue?logo=linux&logoColor=white)](#install)
[![Latest release](https://img.shields.io/github/v/release/senbonhb/OmaMusic?label=release)](https://github.com/senbonhb/OmaMusic/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/senbonhb/OmaMusic/total?label=downloads)](https://github.com/senbonhb/OmaMusic/releases)

A music player for Linux, built for **Omarchy** (Arch Linux), for people who keep their own
music files and want them played untouched. Plays `.flac`, `.mp3`, `.mp4` and `.m4a`. No
streaming; the network is used only when you import, look up lyrics, or switch Soulseek on.

- Native sample rate output, with a bit-perfect option
- Albums, artists, playlists, queue and video
- Import YouTube or Spotify playlists as local files
- **FLAC search and download** over Soulseek, with sharing back ([details](#flac-from-soulseek))
- Synced lyrics in Now Playing, from your own `.lrc` files and tags or from [LRCLIB](https://lrclib.net)
- Tray player menu on any desktop, Omarchy bar dropdown, media keys

## Install

OmaMusic runs on 64-bit Intel/AMD Linux. There is no Windows or macOS version.

| System | How to install |
| --- | --- |
| Arch, Omarchy | `makepkg -si` with the release `PKGBUILD` |
| Ubuntu 24.04+, Debian 13+ | `.deb` |
| Fedora | `.rpm` |
| Other distributions | AppImage |

### Ubuntu, Debian, Fedora and others

Download a package from the [releases page](https://github.com/senbonhb/OmaMusic/releases):

```bash
sudo apt install ./omamusic-linux-x86_64.deb       # Ubuntu, Debian
sudo dnf install ./omamusic-linux-x86_64.rpm       # Fedora
chmod +x omamusic-linux-x86_64.AppImage && ./omamusic-linux-x86_64.AppImage   # anything else
```

Releases up to v1.1.1 use older file names, such as `OmaMusic_1.1.0_amd64.deb`.

The AppImage still needs the system's PipeWire and ALSA libraries. On GNOME, the tray needs
the AppIndicator extension. The bar dropdown is Omarchy only.

### Arch and Omarchy

First update the whole system, so the dependencies are not installed on top of older graphics
libraries:

```bash
sudo pacman -Syu
```

Then download `PKGBUILD` from the
[latest release](https://github.com/senbonhb/OmaMusic/releases/latest) into an empty folder,
and in that folder run:

```bash
makepkg -si                                        # system package, with its dependencies
```

It downloads the release's built program, so nothing is compiled. It needs `base-devel`.

On Omarchy, add the bar dropdown for your user:

```bash
mkdir -p ~/.config/omarchy/plugins
cp -rT /usr/share/omamusic/omarchy-plugin ~/.config/omarchy/plugins/senbon.omamusic
omarchy bar put senbon.omamusic --section right
omarchy restart shell
```

To install for the current user only instead (no sudo), run this from the top of the
checkout. It needs [mise](https://mise.jdx.dev), Rust 1.92+, `clang`, `pkgconf` and the
libraries listed below:

```bash
./scripts/install.sh                               # installs to ~/.local, with the dropdown
```

### Run without installing

```bash
sudo pacman -S --needed webkit2gtk-4.1 gtk3 libpipewire alsa-lib dbus
./scripts/build-binaries.sh                        # needs Rust 1.92+, Node.js, clang, pkgconf
./dist/omamusic-linux-x86_64
```

Keep the two files in `dist/` together: the app starts `omamusicd-linux-x86_64` from its own
folder.

### Native sample rates

To let PipeWire switch to each song's sample rate, copy the config once. From a system
package:

```bash
mkdir -p ~/.config/pipewire/pipewire.conf.d
cp /usr/share/omamusic/omamusic-rates.conf ~/.config/pipewire/pipewire.conf.d/
systemctl --user restart pipewire pipewire-pulse
```

From a source checkout, copy `packaging/pipewire/omamusic-rates.conf` instead. The AppImage
does not include it.

## Use

The app reads `~/Music`; add more folders under **Folders**.

```
Space  play/pause      ← →  seek 5s      Ctrl+← →  previous/next
/      search (or Ctrl+F)  Esc  close/clear  Enter  play row
```

Closing the window keeps the music playing. **Quit OmaMusic** (tray menu or bar dropdown)
stops everything.

Click the tray icon for the player menu: track details, play controls, seek, volume and
bit-perfect. It needs a tray that supports StatusNotifierItem: KDE Plasma, Waybar and most
others do; GNOME needs the AppIndicator extension.

No tray icon on Hyprland? The bar draws it, so check that yours has a tray. In Waybar, add
`"tray"` to a module list such as `modules-right` in `~/.config/waybar/config.jsonc`, then
restart Waybar.

The Arch package installs the GStreamer plugins for video. With `install.sh`, install them
yourself:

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

Imports need these programs, which the Arch package installs; **Cancel** stops one that is running.

```bash
sudo pacman -S yt-dlp ffmpeg nodejs curl           # curl is for Spotify links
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

## FLAC from Soulseek

Search, download and share lossless music on [Soulseek](https://www.slsknet.org), a
peer-to-peer network, from the **Discover** page. It is off until you switch it on.

**Turn it on.** Open **Discover** and tick **Soulseek FLAC downloads**. There is no login: an
account is made for you and kept in `~/.config/omamusic/soulseek.toml`, readable only by you.
Once it says *Signed in*, you can search.

**Search.** Only FLAC files are listed, with bit depth and sample rate where the sharer states
them, size, and whether the sharer is free now or has a queue. Switch between two views:

- **List**: one row per folder; open it to see the files.
- **Grid**: a tile per folder, square for several songs and round for one. Click a tile for its
  files. Only songs that match your search are listed, so a round tile may be one song out of
  a larger album.

**Download.** Take one file or the whole folder, watch the progress, or cancel. Each file is
checked to be real FLAC, saved to `~/Music/OmaMusic/<folder>/` and added to your library. It
then appears under the **FLAC** toggle like any other song.

**Share.** Other users see only `~/Music/OmaMusic Shared/`. Nothing goes there by itself:
press the share button on a FLAC song (shown while the switch is on), or put files in the
folder yourself. To stop sharing a file, delete it from that folder. Shared copies are not
listed in your library a second time.

**Know before you use it**

- Others see your IP address, as with any peer-to-peer network.
- You stay signed in and sharing while the switch is on, even with the window closed. Turn it
  off, or quit OmaMusic, to disconnect.
- Results do not say what is free to copy. Check a release's licence before you download or
  share it.
- Names and tags are the sharer's own and can be wrong. The app checks that a file is FLAC,
  not which song it is; compare its length with the official track list if it matters.
- Other users connect to you on TCP port 2234. With a firewall blocking it, some of them may
  be unreachable.
- A rare search can come back empty; try fewer or broader words.

## Develop

Needs Rust 1.92+, Node.js, `clang`, `pkgconf`, `ffmpeg` (tests) and the libraries above.

```bash
cargo run                            # the app (quit an installed OmaMusic first)
cargo test                           # unit and integration tests, silent
cargo clippy --all-targets           # lints
cargo fmt --all                      # formatting
node scripts/test-plugin-model.mjs   # bar plugin parser test
node scripts/test-grouping.mjs       # how songs, albums and artists are grouped
./scripts/build-binaries.sh          # release binaries into dist/
./scripts/package-linux.sh           # release packages into dist/ (on Ubuntu 24.04)
python3 scripts/make-logo.py         # regenerate icons (needs librsvg)
```

Release packages are built on Ubuntu 24.04, so that they also run on newer systems. Pushing
a `v*` tag makes [the release workflow](.github/workflows/release.yml) build them and attach
them to a draft release, or to the release already made for that tag. The workflow also lists
the system packages the script needs.

`cargo run` builds the UI only if it has not been built. When editing the UI, use
`npm run tauri dev` in `ui/` for live reload.

## Layout

```
app/                 the window: Tauri shell in Rust
ui/                  the window's interface: React, TypeScript, CSS
daemon/src/          omamusicd
  audio/             decoding, output, playback engine
  library/           database, folder scanning, tags, playlists
  server/            command socket, video stream
  import/            YouTube and Spotify links, downloads through yt-dlp
  discover/          Soulseek account, search, downloads and sharing
  desktop/           tray icon, media keys
protocol/            messages shared by the daemon and its clients
plugin/              Omarchy bar dropdown (QML)
packaging/           Arch package, Linux packages, PipeWire sample rate config
scripts/             build, install, icons, tests
assets/              the logo, drawn in text
vendor/              patched cpal, see vendor/README.md
```

The daemon (`omamusicd`) does all playback and library work. The window and the bar dropdown
are clients of its socket, which is why music continues when the window is closed.

| Language | Where | Why |
| --- | --- | --- |
| Rust | `app/`, `daemon/`, `protocol/` | audio, library, IPC, desktop integration |
| TypeScript, HTML, CSS | `ui/src/` | the window's interface, rendered by Tauri's webview |
| QML, JavaScript | `plugin/` | Omarchy's bar only loads QML plugins |

## License

Copyright (c) 2026 senbon. Licensed under the [GNU General Public License v3.0 only](LICENSE)
(`GPL-3.0-only`). The patched `cpal` in `vendor/` keeps its own license.
