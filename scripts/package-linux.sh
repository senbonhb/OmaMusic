#!/usr/bin/env bash
# Builds a .deb, an .rpm and an AppImage into dist/. Run it on Ubuntu 24.04, so
# the files also run on newer systems; packaging/linux/Containerfile has one.
set -euo pipefail
cd "$(dirname "$0")/.."

export CARGO_TARGET_DIR=$PWD/target/pkg
# Keep the builder's home directory out of the shipped binaries.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build"

(cd apps/desktop && npm ci --no-fund --no-audit)
# The window's build takes these along, so they are built first.
cargo build --locked --release -p omamusicd
rm -rf "$CARGO_TARGET_DIR/release/bundle"
(cd apps/desktop && npx tauri build --config ../../packaging/linux/bundle.json -- --locked)

mkdir -p dist
rm -f dist/*.deb dist/*.rpm dist/*.AppImage
cp "$CARGO_TARGET_DIR"/release/bundle/{deb/*.deb,rpm/*.rpm,appimage/*.AppImage} dist/
(cd dist && sha256sum -- *.deb *.rpm *.AppImage > SHA256SUMS)
ls -lh dist
