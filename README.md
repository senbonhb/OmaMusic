<img src="assets/icons/icon.svg" alt="" width="96">

# OmaMusic

A local, lossless music player for people who keep their own music files and want them played
untouched.

[![CI](https://github.com/senbonhb/OmaMusic/actions/workflows/ci.yml/badge.svg)](https://github.com/senbonhb/OmaMusic/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/senbonhb/OmaMusic?label=release)](https://github.com/senbonhb/OmaMusic/releases/latest)
[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue)](LICENSE)

![The library](docs/screenshots/library.png)

| Albums | Now Playing |
| --- | --- |
| ![Albums as a grid of covers](docs/screenshots/albums.png) | ![The current song over its blurred artwork](docs/screenshots/now-playing.png) |

## Features

- Plays FLAC, MP3, MP4, M4A, WAV, AIFF, Ogg Vorbis and Opus at the native sample rate, with a
  bit-perfect option and a choice of output device
- Albums, artists, playlists, queue and video
- Synced lyrics, from your own files or [LRCLIB](https://lrclib.net)
- Tray menu and media keys; an optional bar dropdown for Omarchy
- **Discover**: YouTube's top songs by country, downloaded with a click; mixes made from your
  own library; and a YouTube search
- Quality check for lossless files, volume levelling and your own listening history
- Import YouTube or Spotify playlists as local files, and playlists from other players
- Optional FLAC search and sharing over Soulseek

OmaMusic is local first: your library plays fully offline, and there is no streaming. The
network is used when you import or download, look up lyrics, open **Discover** or switch
Soulseek on. Discover is on by default: opening its top songs asks YouTube Music for the chart
of your country and its cover art.

## Install

OmaMusic currently runs on 64-bit Intel/AMD Linux with a Vulkan-capable GPU driver. Download a package from the
[latest release](https://github.com/senbonhb/OmaMusic/releases/latest):

| System | File |
| --- | --- |
| Ubuntu 24.04+, Debian 13+ | `.deb` |
| Fedora | `.rpm` |
| Arch-based | `PKGBUILD`, then `makepkg -si` |
| Other distributions | `.AppImage` |

Exact commands, building from source and sample rate setup are in
[docs/install.md](docs/install.md).

## Documentation

- [Using OmaMusic](docs/guide.md): keys, tray, lyrics, imports and Soulseek
- [Contributing](CONTRIBUTING.md): building, testing and the source layout
- [Releasing](docs/RELEASING.md) and [roadmap](docs/ROADMAP.md)
- [Changelog](CHANGELOG.md)

## License

Copyright (c) 2026 Senbon. Licensed under the [GNU General Public License v3.0 only](LICENSE)
(`GPL-3.0-only`). The patched `cpal` in `vendor/` keeps its own license.
