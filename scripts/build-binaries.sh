#!/usr/bin/env bash
# Builds release binaries into bin/, ready to run from there.
set -euo pipefail
cd "$(dirname "$0")/.."

(cd apps/desktop && npm ci --no-fund --no-audit && npm run build)
# Keep the builder's home directory out of the shipped binaries.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build"
# A separate target directory, so these flags do not force everyday builds to start over.
export CARGO_TARGET_DIR=target/dist
cargo build --locked --release

mkdir -p bin
for name in omamusic omamusicd omamusicctl; do
  install -m755 "target/dist/release/$name" "bin/$name"
done
ls -lh bin
