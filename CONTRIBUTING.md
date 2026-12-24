# Contributing

Branches, versions and releases are described in [docs/RELEASING.md](docs/RELEASING.md), and the
3.0 plan in [docs/ROADMAP.md](docs/ROADMAP.md).

## Set up

Needs Rust 1.100+, `clang`, `cmake`, `pkgconf`, `ffmpeg` (tests), Node.js (one test script) and
the system libraries: the list the CI installs is in [ci.yml](.github/workflows/ci.yml).

```bash
cargo run -p omamusic                # the app (quit an installed OmaMusic first)
cargo build --release && cargo run --release -p omamusic   # faster; builds the daemon too
cargo test                           # unit and integration tests, silent
cargo clippy --all-targets           # lints
cargo fmt --all                      # formatting
node scripts/test-plugin-model.mjs   # bar plugin parser test
./scripts/build-binaries.sh          # release binaries into dist/
./scripts/package-linux.sh           # release packages into dist/ (on Ubuntu 24.04)
python3 scripts/make-logo.py         # regenerate icons (needs librsvg)
```

The app runs the audio service itself unless an `omamusicd` sits beside it. To keep a test run
away from your own library, set `OMAMUSIC_HOME`, `OMAMUSIC_MUSIC_DIR` and `OMAMUSIC_SOCK`;
`OMAMUSIC_OUTPUT=null` makes no sound.

Release packages are built on Ubuntu 24.04, so that they also run on newer systems. Pushing
a `v*` tag makes [the release workflow](.github/workflows/release.yml) build them and attach
them to a draft release, or to the release already made for that tag.

## Before you commit

CI runs these on `main`, `author` and pull requests to `main`:

```bash
./scripts/check-version.sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
node scripts/test-plugin-model.mjs
```

## Commit messages

One change per commit, as `type: what changed`, with a type from `feat`, `fix`, `docs`,
`refactor`, `test`, `build`, `ci` or `chore`. For example, `fix: keep the queue after a rescan`.

## Layout

```
gui/                 the window: Rust with gpui-kit; its font is in assets/fonts
daemon/src/          omamusicd
  audio/             decoding, output, playback engine
  library/           database, folder scanning, tags, playlists
  server/            command socket, video stream
  import/            YouTube and Spotify links, downloads through yt-dlp
  discover/          Soulseek account, search, downloads and sharing
  desktop/           tray icon, media keys
protocol/            messages shared by the daemon and its clients
plugin/              Omarchy bar dropdown (QML)
packaging/           Arch package, desktop entry, PipeWire sample rate config
scripts/             build, install, packages, icons, tests
assets/              the logo, drawn in text, and the icons made from it
vendor/              patched cpal, see vendor/README.md
```

The daemon (`omamusicd`) does all playback and library work. The window and the bar dropdown
are clients of its socket, which is why music continues when the window is closed.

The window's text is [Inter](https://rsms.me/inter/) 4.1, under the SIL Open Font License.
Animations stop when the system asks for reduced motion.
