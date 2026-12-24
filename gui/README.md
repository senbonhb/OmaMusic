# The 3.0 window (gpui-kit)

The rebuild from [the roadmap](../docs/ROADMAP.md), page by page. It is checked by CI but not yet
released. Needs Rust 1.100+, `cmake` and a working Vulkan driver (without the driver it says so and
exits).

Quit an installed OmaMusic first (tray menu or bar dropdown), or the window talks to its older
audio service. Then, from this folder:

```bash
cargo run --release
```

The window starts its own audio service. A debug build (`cargo run`) does too, but scans large
libraries slowly. It reads your real library. Closing the window leaves the music playing and the program ready:
run it again to get the window back. **Quit OmaMusic** at the bottom of the sidebar, `Ctrl+Q` or the
tray's Quit ends it.

## What to try

| Where | What |
|---|---|
| Anywhere | Ctrl+1 to Ctrl+7 for the pages, `/` or Ctrl+F to search, Space, ← → to seek, Esc to go back, Ctrl+Q to quit |
| Library | Search, All / Video / FLAC, Play, Shuffle, double click a song, Play next, `+` and `⋯` on a row |
| Albums, Artists | Open a card, go back, check the grid keeps its place |
| Playlists | Create one, add songs with `⋯`, reorder and remove, Delete playlist (two clicks) |
| Queue | Double click to jump, Play next, move up and down, ✕ or Delete to remove |
| Player bar | Shuffle, repeat (off, queue, one song), output device; restart and press play |
| Folders | Add folder (the system's picker), Rescan, Remove, import a link |
| Discover | The switch, a search, List and Grid, download, cancel, share from a FLAC row |
| Opening | The wall of blocks, once per run; any key or click skips it |
| Now Playing | Click the song in the bottom bar: blurred artwork, Up next, Lyrics, Open video |
| Lyrics | The sung line grows and stays centred; click a line to jump; scroll away and it returns |
| Window | Resize it, down to 720 × 480 |

## Different from the current app

- Playlists have their own page instead of a place in the sidebar.
- The queue is a page, not a panel.
- A video opens in the system's player, with the song paused. There is no theater mode.
- A closed window comes back on the same page, but without the search, an opened album or
  playlist, or the scroll position.
- The tray and the Omarchy bar still open the released app, not this trial.

## Look and motion

Text is [Inter](https://rsms.me/inter/) 4.1, bundled in `assets/fonts` under the SIL Open Font
License. Pages, Now Playing, cover changes and lyrics are animated; all of it stops when the
system asks for reduced motion.
