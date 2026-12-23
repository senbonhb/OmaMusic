#!/usr/bin/env bash
# Builds a .deb, an .rpm, an AppImage and the archive that the Arch PKGBUILD installs into
# dist/, with that PKGBUILD. Run it on Ubuntu 24.04, so the files also run on newer
# systems; .github/workflows/release.yml does.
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

# The Arch package's files, laid out as they are installed.
tree=$CARGO_TARGET_DIR/arch
rm -rf "$tree"
for bin in omamusic omamusicd; do
  install -Dm755 "$CARGO_TARGET_DIR/release/$bin" "$tree/usr/bin/$bin"
done
install -Dm644 packaging/arch/omamusic.desktop "$tree/usr/share/applications/omamusic.desktop"
icons=$tree/usr/share/icons/hicolor
install -Dm644 app/icons/icon.png "$icons/256x256/apps/omamusic.png"
install -Dm644 app/icons/icon-512.png "$icons/512x512/apps/omamusic.png"
install -Dm644 app/icons/icon.svg "$icons/scalable/apps/omamusic.svg"
install -d "$tree/usr/share/omamusic/omarchy-plugin"
cp -r plugin/. "$tree/usr/share/omamusic/omarchy-plugin/"
install -Dm644 packaging/pipewire/omamusic-rates.conf "$tree/usr/share/omamusic/omamusic-rates.conf"
install -Dm644 README.md "$tree/usr/share/doc/omamusic/README.md"
install -Dm644 -t "$tree/usr/share/doc/omamusic/docs" docs/install.md docs/guide.md
install -Dm644 LICENSE "$tree/usr/share/licenses/omamusic/LICENSE"
tar -C "$tree" --owner=0 --group=0 -czf "dist/$package.tar.gz" usr

sum=$(sha256sum "dist/$package.tar.gz" | cut -d' ' -f1)
sed "s/^sha256sums=.*/sha256sums=('$sum')/" packaging/arch/PKGBUILD > dist/PKGBUILD
(cd dist && sha256sum -- "$package".{deb,rpm,AppImage,tar.gz} PKGBUILD > SHA256SUMS)
ls -lh dist
