# Contributing

Branches, versions and releases are described in [docs/RELEASING.md](docs/RELEASING.md), and the
3.0 plan in [docs/ROADMAP.md](docs/ROADMAP.md).

## Set up

Needs Rust 1.92+, Node.js, `clang`, `pkgconf`, `ffmpeg` (tests) and the system libraries: the list the CI installs is in
[ci.yml](.github/workflows/ci.yml).

```bash
cargo run                            # the app (quit an installed OmaMusic first)
cargo test                           # unit and integration tests, silent
cargo clippy --all-targets           # lints
cargo fmt --all                      # formatting
node scripts/test-plugin-model.mjs   # bar plugin parser test
node scripts/test-grouping.mjs       # how songs, albums and artists are grouped
./scripts/build-binaries.sh          # release binaries into dist/
./scripts/package-linux.sh           # release packages into dist/ (on Ubuntu 24.04)
python3 scripts/make-logo.py         # regenerate icons (needs librsvg)
```

Release packages are built on Ubuntu 24.04, so that they also run on newer systems. Pushing
a `v*` tag makes [the release workflow](.github/workflows/release.yml) build them and attach
them to a draft release, or to the release already made for that tag. The workflow also lists
the system packages the script needs.

`cargo run` builds the UI only if it has not been built. When editing the UI, use
`npm run tauri dev` in `ui/` for live reload.

## Before you commit

CI runs these on `main`, `author` and pull requests to `main`:

```bash
./scripts/check-version.sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
node scripts/test-plugin-model.mjs
node scripts/test-grouping.mjs
```

## Commit messages

One change per commit, as `type: what changed`, with a type from `feat`, `fix`, `docs`,
`refactor`, `test`, `build`, `ci` or `chore`. For example, `fix: keep the queue after a rescan`.

## Layout

```
app/                 the window: Tauri shell in Rust
ui/                  the window's interface: React, TypeScript, CSS
daemon/src/          omamusicd
  audio/             decoding, output, playback engine
  library/           database, folder scanning, tags, playlists
  server/            command socket, video stream
  import/            YouTube and Spotify links, downloads through yt-dlp
  discover/          Soulseek account, search, downloads and sharing
  desktop/           tray icon, media keys
protocol/            messages shared by the daemon and its clients
plugin/              Omarchy bar dropdown (QML)
packaging/           Arch package, Linux packages, PipeWire sample rate config
scripts/             build, install, icons, tests
assets/              the logo, drawn in text
vendor/              patched cpal, see vendor/README.md
```

The daemon (`omamusicd`) does all playback and library work. The window and the bar dropdown
are clients of its socket, which is why music continues when the window is closed.

| Language | Where | Why |
| --- | --- | --- |
| Rust | `app/`, `daemon/`, `protocol/` | audio, library, IPC, desktop integration |
| TypeScript, HTML, CSS | `ui/src/` | the window's interface, rendered by Tauri's webview |
| QML, JavaScript | `plugin/` | Omarchy's bar only loads QML plugins |
