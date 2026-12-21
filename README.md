```
   ___              __  __           _
  / _ \ _ __  __ _ |  \/  |_  _  ___(_) __
 | (_) | '  \/ _` || |\/| | || |(_-<| |/ _|
  \___/|_|_|_\__,_||_|  |_|\_,_|/__/|_|\__|   ♫  local · lossless · yours
```

A music player for **Omarchy** (Arch Linux), for people who keep their own music
files and want them played untouched. Plays `.flac`, `.mp3` and `.mp4`. No accounts,
no streaming.

```
♫  native sample rate, bit-perfect option      ♫  Omarchy bar dropdown, tray, media keys
♫  albums, artists, playlists, queue, video    ♫  "Listening to OmaMusic" on Discord
```

## Install

Download the package from [Releases](https://github.com/senbonhb/OmaMusic/releases), then:

```bash
sudo pacman -U omamusic-*-x86_64.pkg.tar.zst
```

Or build from source:

```bash
git clone https://github.com/senbonhb/OmaMusic.git
cd OmaMusic/packaging/arch && makepkg -si
```

Run `omamusic`. It reads `~/Music`; add more under **Folders**. The install message
shows how to add the bar dropdown and enable native sample rates.

## Good to know

- **Quit:** closing the window keeps the music playing. Quit from the tray or with `omamusicctl quit`.
- **Video:** `sudo pacman -S gst-plugins-good gst-plugins-bad gst-libav gst-plugin-dav1d`
- **Discord:** needs the desktop app, not the web one. Switch it off in the tray menu.

```
Space  play/pause      ← →  seek 5s      Ctrl+← →  prev/next
/      search          Esc  close/clear  Enter     play row
```

## Develop

Needs Rust, Node.js and the libraries listed in [`PKGBUILD`](packaging/arch/PKGBUILD).

```bash
cargo run             # the app (quit an installed OmaMusic from its tray first)
cargo test            # needs ffmpeg; silent
./scripts/install.sh  # install to ~/.local (needs mise)
```

`cargo run` builds the UI only if it has not been built. When editing the UI, use
`npm run tauri dev` in `apps/desktop/` for live reload.

`crates/` audio daemon and protocol · `apps/desktop/` window (Tauri + React) ·
`omarchy-plugin/` bar dropdown · [`vendor/`](vendor/README.md) patched `cpal`

## License

[MIT](LICENSE). The patched `cpal` in `vendor/` keeps its own license.
