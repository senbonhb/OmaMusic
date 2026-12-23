# Trial window (gpui-kit)

Phase 2 of [the roadmap](../docs/ROADMAP.md): a go or no-go check of gpui-kit against the real
audio service. It is not part of releases or CI. Needs Rust 1.100+ and a working Vulkan driver.

Quit an installed OmaMusic first (tray menu or bar dropdown), then from this folder:

```bash
cargo run --release --manifest-path ../Cargo.toml -p omamusicd   # terminal 1
cargo run --release                                              # terminal 2
```

A debug build (`cargo run` alone) starts the service itself, but scans large libraries slowly.
It reads your real library. Closing the window leaves the music playing.

Try: double click and Enter on a row, arrows and End, Space, Ctrl+Left and Right, Left and Right,
dragging the seek and volume sliders, Bit-perfect, and resizing the window.

In the trial: track table, cover art and the player bar. Not in it: sidebar, search, albums,
artists, playlists, queue, lyrics, imports, Discover and video.
