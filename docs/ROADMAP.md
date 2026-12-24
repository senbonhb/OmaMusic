# Roadmap to 3.0

The window is rebuilt with [gpui-kit](https://github.com/longbridge/gpui-kit). The daemon, its
socket protocol and the Omarchy dropdown stay.

## Phases

1. **Groundwork:** branch and version rules, CI, documentation.
2. **Trial build:** a gpui-kit window on the daemon with a large track list, cover art and a seek
   bar. Then go or no-go.
3. **Portability:** audio, media keys, tray, local socket and file paths on each system.
4. **Rebuild:** page by page, each design agreed before it is built. All pages are built in `gui/`; next is
   testing them and closing the gaps listed in [its README](../gui/README.md).
5. **Ship:** packages, betas, manual testing, merge to `main`, tag `v3.0.0`.

Before shipping, 3.0 also gets the basics other players have: repeat and shuffle, play next,
resuming after a restart, WAV, AIFF, Ogg Vorbis and Opus, and a choice of output device. These
are built; hard testing across distributions comes next.

## Linux first

All work, testing and CI is for Linux until the rebuild is complete there. The audio service already
keeps its system-specific code apart, which is as far as Windows and macOS go for now.

## Working decisions

These can still change.

- Linux for 3.0. Windows and macOS are not worked on until it is done.
- Video opens in an external player.
- All current features stay; the networked ones are off until switched on.
- The interface is redesigned with gpui-kit themes, not copied.
- The name stays OmaMusic.
