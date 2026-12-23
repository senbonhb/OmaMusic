# Roadmap to 3.0

The window is rebuilt with [gpui-kit](https://github.com/longbridge/gpui-kit). The daemon, its
socket protocol and the Omarchy dropdown stay.

## Phases

1. **Groundwork:** branch and version rules, CI, documentation.
2. **Trial build:** a gpui-kit window on the daemon with a large track list, cover art and a seek
   bar. Then go or no-go.
3. **Portability:** audio, media keys, tray, local socket and file paths on each system.
4. **Rebuild:** page by page, each design agreed before it is built.
5. **Ship:** packages, betas, manual testing, merge to `main`, tag `v3.0.0`.

## Where each system stands

- **Linux:** complete; the released app. The trial window passed its go or no-go check.
- **Windows and macOS:** the audio service and protocol type-check. They have never been run there.
  Still missing: tray and media keys, sample rate switching and bit-perfect output, packages,
  and testing of file paths (on Windows, `canonicalize` returns `\\?\` paths).

## Working decisions

These can still change.

- Linux for 3.0, then Windows, then macOS.
- Video opens in an external player.
- All current features stay; the networked ones are off until switched on.
- The interface is redesigned with gpui-kit themes, not copied.
- The name stays OmaMusic.
