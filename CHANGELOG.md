# Changelog

## 3.1.0-beta.1

Quit OmaMusic before upgrading; your library, playlists and settings are kept.

### Added
- Larger or smaller cards: a slider over the grids, and `Ctrl` `+`, `-` and `0`.
- A new **Discover** page: YouTube's weekly top songs by country (and by genre for the United
  States), with albums and cover art from YouTube Music, downloaded with a click; mixes made
  from your own library; and a YouTube search without pasting links.
- **Your listening**: your most played artists and songs by week, month or all time.
- Import M3U and PLS playlists, and playlists, ratings and play counts from iTunes,
  Rhythmbox and Strawberry.
- Drop songs, folders or playlists on the window.
- Star ratings.
- **Quality check**: whether lossless files look genuine, upsampled, padded or damaged, with
  a score, reasons and, in dev mode, a spectrogram.
- Volume levelling, from ReplayGain tags or measured. Off by default and with bit-perfect.

### Changed
- Opening Discover now goes online, for YouTube Music's charts. Switching Soulseek on still replaces
  them with its search.
- Genres are now read from your files, so the first start after upgrading scans them again.

## 3.0.0

A new window, built with [gpui-kit](https://github.com/longbridge/gpui-kit). Quit OmaMusic before
upgrading; your library, playlists and settings are kept.

### Changed
- The window is new: its own pages for Playlists and Queue, and Now Playing over the blurred
  artwork. It needs a GPU driver with Vulkan support, and no longer WebKitGTK or GStreamer.
- A video opens in your system's video player. The window has no theater mode.
- The `.deb` and `.rpm` packages are now called `omamusic`, and replace `oma-music`.
- Building needs Rust 1.100 and `cmake`, and no longer Node.js.
- The README is shorter; install and usage instructions are in `docs/`.
- Added CI, contributing notes, issue templates and written rules for branches and versions.

### Added
- Repeat the queue or one song, and a shuffle mode that can be turned off again.
- **Play next**, and reordering the queue.
- The queue and position come back after a restart, paused where you left off.
- WAV, AIFF, Ogg Vorbis and Opus files.
- A choice of output device. With bit-perfect on, a chosen device that is missing is never
  replaced by another, so nothing plays at full volume through the wrong speakers.
- **Quit OmaMusic** in the window, and `Ctrl+Q`, for desktops without a tray.

The Omarchy dropdown plays the new formats and keeps its queue, without the new controls.

### Fixed
- A music folder on a drive that is not mounted no longer empties the library, playlists and
  queue at the next start.
- The first scan of a large library takes seconds, not minutes: 50,000 songs went from six and
  a half minutes to 16 seconds.
- Large libraries load and start playing at once. With 10,000 tracks, both took about two
  seconds.
- Line breaks in a title no longer spill out of its row. Files skipped because their name is not
  valid text are now named in the log.

## 2.0.2

### Changed
- On Arch, `PKGBUILD` is the only file needed. It installs the release's built program from
  `omamusic-linux-x86_64.tar.gz`, so nothing is compiled.
- The package no longer prints setup notes after installing; they are in the README.

## 2.0.1

### Changed
- The license is now GPL-3.0-only.
- The Arch package installs everything the app's features use, including `yt-dlp`, `ffmpeg`,
  `nodejs`, `curl` and the video plugins.
- The release's `PKGBUILD` builds on its own from the tagged source; download it with
  `omamusic.install`.

### Notes
- Update the system (`sudo pacman -Syu`) before building the package.
- The tray icon needs a bar with a tray, such as Waybar with its `tray` module.

## 2.0.0

### Changed
- Release files are named `name-os-architecture`, such as `omamusic-linux-x86_64.deb`.
  Installed commands keep their names.
- Binaries are no longer kept in the repository; `scripts/build-binaries.sh` puts them in `dist/`.
- The source tree is flatter, with one folder for each program.

### Removed
- The `omamusicctl` command-line tool.
- The container recipe for building packages; the release workflow builds them.

## 1.1.0

### New
- Packages for other Linux distributions: a `.deb` (Ubuntu 24.04+, Debian 13+), an `.rpm`
  (Fedora) and an AppImage, 64-bit Intel/AMD. Each includes the window, the background
  service and `omamusicctl`.

### Notes
- The AppImage needs the system's PipeWire and ALSA libraries.
- On GNOME, the tray icon needs the AppIndicator extension. The bar dropdown is Omarchy only.
- Tested by installing and playing to a silent output in containers; sound and tray on real
  Ubuntu and Fedora desktops have not been tried.

## 1.0.0

### New
- **FLAC from Soulseek.** A new **Discover** page, off until you switch it on:
  - No login; an account is made for you and saved on your computer.
  - Search for FLAC only, with quality, size and whether the sharer is free.
  - View results as a list, or as a grid with squares for albums and circles for single songs.
  - Download one song or a whole folder, with progress and cancel. Each file is checked to be
    real FLAC and added to your library.
  - Share back from `~/Music/OmaMusic Shared/` only, using the share button on a FLAC song.
- **Synced lyrics** in Now Playing, with the current line centred and click-to-seek. They come
  from `.lrc` files, tags, or LRCLIB; online lookup can be switched off.

### Notes
- Soulseek is peer to peer: other users see your IP address, and you stay signed in and sharing
  while the switch is on, even with the window closed. Quit OmaMusic to stop.
- Search results do not say what is free to copy. Check a release's licence before you download
  or share it.
- Names and tags on downloaded files are the sharer's own and can be wrong.
- Online lyrics send the song's title, artist, album and length to lrclib.net.
- Building from source now needs Rust 1.91 or newer.

## 0.1.2

### New
- Import YouTube and YouTube Music playlists as local files, with a matching playlist.
- Import a Spotify playlist, album or song from its public link, without logging in. Spotify
  supplies the song list; the audio is the official upload found on YouTube.
- `omamusicctl import <link>` and `omamusicctl cancel-import`.
- M4A files are now played.
- **All | Video | FLAC** toggle in Songs, Albums, Artists and playlists.
- Animated startup: a wall of blocks breaks open to reveal the logo. Click or press a key to skip.
- Transitions for sections, Now Playing, the queue and notices.
- Animations are off when the system asks for reduced motion.

### Changed
- Artists are grouped by the first-named artist, so guest credits no longer create extra entries.
- Albums are grouped by title and first-named artist.
- Songs saved more than once are listed once, as the best copy. Playlists and files are unchanged.

### Fixed
- Opening the queue no longer shifts the whole window sideways.
- Video tracks show their cover while the video loads.
- A file added while a scan was running could be dropped from the library.

### Notes
- Imports need `yt-dlp` and Node.js; Spotify links also need `curl`.
- YouTube audio is lossy and is not converted to FLAC.
- Downloading is against YouTube's terms of service. Import only music you have the right to copy.
- Spotify shows only the first 100 songs of a long playlist.

### Upgrading
If both a system package and a `~/.local/bin` install are present, the older one may still be
started from a terminal. Upgrade the package or remove it with `sudo pacman -R omamusic`.
