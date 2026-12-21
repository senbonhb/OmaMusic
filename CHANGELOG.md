# Changelog

## 0.1.2

### New
- Import YouTube and YouTube Music playlists as local files, with a matching playlist.
- Import a Spotify playlist, album or song from its public link, without logging in. Spotify
  supplies the song list; the audio is the official upload found on YouTube.
- `omamusicctl import <link>` and `omamusicctl cancel-import`.
- M4A files are now played.
- Synced lyrics in Now Playing, with the current line centred and click-to-seek. They come from
  `.lrc` files, tags, or LRCLIB; online lookup can be switched off.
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
- Imports need `yt-dlp` and Node.js; Spotify links and online lyrics need `curl`.
- YouTube audio is lossy and is not converted to FLAC.
- Downloading is against YouTube's terms of service. Import only music you have the right to copy.
- Spotify shows only the first 100 songs of a long playlist.

### Upgrading
If both a system package and a `~/.local/bin` install are present, the older one may still be
started from a terminal. Upgrade the package or remove it with `sudo pacman -R omamusic`.
