# The 3.0 window (gpui-kit)

The rebuild from [the roadmap](../docs/ROADMAP.md), page by page. It is checked by CI but not yet
released. Needs Rust 1.100+ and a working Vulkan driver.

Quit an installed OmaMusic first (tray menu or bar dropdown), then from this folder:

```bash
cargo run --release --manifest-path ../Cargo.toml -p omamusicd   # terminal 1
cargo run --release                                              # terminal 2
```

A debug build (`cargo run` alone) starts the service itself, but scans large libraries slowly.
It reads your real library. Closing the window leaves the music playing.

Try: double click and Enter on a row, the add to queue button, search (`/` or Ctrl+F, Esc
clears), All, Video and FLAC, Play and Shuffle, Space, the arrow keys, the seek and volume
sliders, Bit-perfect, and resizing the window.

Built: the sidebar, the Library page and the player bar. Not yet: albums, artists, playlists,
queue, Discover, folders, Now Playing, lyrics and imports.
