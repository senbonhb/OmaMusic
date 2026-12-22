#!/usr/bin/env bash
# Builds a .deb, an .rpm and an AppImage into dist/. Run it on Ubuntu 24.04, so
# the files also run on newer systems; .github/workflows/release.yml does.
set -euo pipefail
cd "$(dirname "$0")/.."

export CARGO_TARGET_DIR=$PWD/target/pkg
# Keep the builder's home directory out of the shipped binaries.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build"

(cd ui && npm ci --no-fund --no-audit)
# The window's build takes these along, so they are built first.
cargo build --locked --release -p omamusicd
rm -rf "$CARGO_TARGET_DIR/release/bundle"
ui/node_modules/.bin/tauri build --config packaging/linux/bundle.json -- --locked

mkdir -p dist
package=omamusic-linux-$(uname -m)
bundle=$CARGO_TARGET_DIR/release/bundle
cp "$bundle"/deb/*.deb "dist/$package.deb"
cp "$bundle"/rpm/*.rpm "dist/$package.rpm"
cp "$bundle"/appimage/*.AppImage "dist/$package.AppImage"
(cd dist && sha256sum -- "$package".{deb,rpm,AppImage} > SHA256SUMS)
ls -lh dist
