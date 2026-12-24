# Branches, versions and releases

## Branches

- `main` is the default branch and always holds releasable code. Only urgent fixes go straight to it.
- `author` is where the 3.0 rebuild happens. Test a change, then commit and push it.
- Merge `author` into `main` by pull request, once the rework is complete enough, CI passes and
  the manual checks below pass.

Merging does not release anything. Only pushing a `v*` tag does.

## Version numbers

Versions are `MAJOR.MINOR.PATCH`, such as `3.12.4`. A part may have any number of digits, with
no leading zeros (`3.1.0`, never `3.01.00`).

| Part | Goes up when | Then |
| --- | --- | --- |
| MAJOR | settings, the library database or the socket protocol stop being compatible, or the app is rebuilt | MINOR and PATCH become 0 |
| MINOR | there are new features | PATCH becomes 0 |
| PATCH | there are only fixes | |

## Tags

A tag is `v` and the version.

| Tag | Meaning | Tag from |
| --- | --- | --- |
| `v3.0.0-alpha.1` | unfinished, for your own testing | `author` |
| `v3.0.0-beta.1` | feature complete, for wider testing | `author` |
| `v3.0.0-rc.1` | expected to be final | `author` |
| `v3.0.0` | stable | `main` |

## Test packages without releasing

On GitHub, open **Actions**, **release**, **Run workflow** and pick the `author` branch. The
packages are attached to that run as `linux-packages`, and no release is made.

## Manual checks

On each distribution you support:

- Install the package, then open the app from the launcher.
- Add a folder; play FLAC, MP3, MP4, M4A, WAV, AIFF, Ogg Vorbis and Opus, including a mono file
  (check both speakers).
- Choose an output device, unplug it, and press play.
- Seek, change volume, skip, and use the media keys and tray menu.
- Close the window: music continues. Quit: it stops.
- Upgrade over the last release: library, playlists and settings are still there.

## Release

1. Set the version in `Cargo.toml`, `app/tauri.conf.json`, `ui/package.json`,
   `plugin/manifest.json` and, for a stable version, `packaging/arch/PKGBUILD`. Run `cargo check`
   and `npm install --package-lock-only` in `ui/` to update the lock files.
2. Move the CHANGELOG's *Unreleased* notes under the new version.
3. Run `./scripts/check-version.sh v3.0.0`, with the version you are releasing.
4. Commit, then tag and push:

   ```bash
   git tag -a v3.0.0 -m "OmaMusic 3.0.0"
   git push origin main v3.0.0
   ```

5. The release workflow builds the packages and makes a draft release. Check it and publish it.

A tag with a `-` makes a draft marked as a pre-release. Package version ordering for
pre-releases is not set up yet (`.deb` and `.rpm` need `~` in place of `-`), so do not give
pre-release packages to other people until it is.
