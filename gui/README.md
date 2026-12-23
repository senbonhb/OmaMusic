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

## What to try

| Where | What |
|---|---|
| Anywhere | Ctrl+1 to Ctrl+7 for the pages, `/` or Ctrl+F to search, Space, ← → to seek, Esc to go back |
| Library | Search, All / Video / FLAC, Play, Shuffle, double click a song, `+` and `⋯` on a row |
| Albums, Artists | Open a card, go back, check the grid keeps its place |
| Playlists | Create one, add songs with `⋯`, reorder and remove, Delete playlist (two clicks) |
| Queue | Double click to jump, ✕ or Delete to remove |
| Folders | Add folder (the system's picker), Rescan, Remove, import a link |
| Discover | The switch, a search, List and Grid, download, cancel, share from a FLAC row |
| Now Playing | Click the song in the bottom bar: Up next, Lyrics, Open video |
| Window | Resize it, down to 720 × 480 |

## Different from the current app

- Playlists have their own page instead of a place in the sidebar.
- The queue is a page, not a panel.
- A video opens in the system's player, with the song paused. There is no theater mode.
- Not carried over yet: the intro animation, the quality badge in the bottom bar, hiding to the
  tray on close and showing the same window again.
