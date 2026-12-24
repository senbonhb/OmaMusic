#!/usr/bin/env bash
# Builds a .deb, an .rpm, an AppImage and the archive that the Arch PKGBUILD installs into
# dist/, with that PKGBUILD. Run it on Ubuntu 24.04, so the files also run on newer
# systems; .github/workflows/release.yml does. Needs rpmbuild, curl and file.
set -euo pipefail
cd "$(dirname "$0")/.."

# The AppImage tool, pinned: the download must match.
linuxdeploy_tag=1-alpha-20251107-1
linuxdeploy_sum=c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d

export CARGO_TARGET_DIR=$PWD/target/pkg
# Keep the builder's home directory out of the shipped binaries.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build"

cargo build --locked --release

version=$(sed -n '/^\[workspace\.package\]/,/^\[workspace\.dependencies\]/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# 3.0.0-beta.1 has to sort before 3.0.0: deb and rpm write that with '~', Arch by joining.
package_version=${version/-/\~}
arch_version=${version/-/}

work=$CARGO_TARGET_DIR/package
rm -rf "$work"
# The files of every package, laid out as they are installed.
tree=$work/tree
for bin in omamusic omamusicd; do
  install -Dm755 "$CARGO_TARGET_DIR/release/$bin" "$tree/usr/bin/$bin"
done
install -Dm644 packaging/linux/omamusic.desktop "$tree/usr/share/applications/omamusic.desktop"
icons=$tree/usr/share/icons/hicolor
install -Dm644 assets/icons/icon.png "$icons/256x256/apps/omamusic.png"
install -Dm644 assets/icons/icon-512.png "$icons/512x512/apps/omamusic.png"
install -Dm644 assets/icons/icon.svg "$icons/scalable/apps/omamusic.svg"
install -d "$tree/usr/share/omamusic/omarchy-plugin"
cp -r plugin/. "$tree/usr/share/omamusic/omarchy-plugin/"
install -Dm644 packaging/pipewire/omamusic-rates.conf "$tree/usr/share/omamusic/omamusic-rates.conf"
install -Dm644 README.md "$tree/usr/share/doc/omamusic/README.md"
install -Dm644 -t "$tree/usr/share/doc/omamusic/docs" docs/install.md docs/guide.md
install -Dm644 LICENSE "$tree/usr/share/licenses/omamusic/LICENSE"

mkdir -p dist
name=omamusic-linux-$(uname -m)

# Debian and Ubuntu. Releases before 3.0 were called oma-music.
cp -a "$tree" "$work/deb"
mkdir "$work/deb/DEBIAN"
cat > "$work/deb/DEBIAN/control" <<CONTROL
Package: omamusic
Version: $package_version
Architecture: $(dpkg --print-architecture)
Maintainer: Senbon <noreply@github.com>
Section: sound
Priority: optional
Homepage: https://github.com/senbonhb/OmaMusic
Depends: libc6 (>= 2.39), libgcc-s1, libasound2t64 | libasound2, libpipewire-0.3-0t64 | libpipewire-0.3-0, libdbus-1-3, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libvulkan1, curl
Recommends: mesa-vulkan-drivers, xdg-desktop-portal, xdg-utils, ffmpeg
Replaces: oma-music
Conflicts: oma-music
Description: Local lossless music player
 Plays your own FLAC, MP3, MP4, M4A, WAV, AIFF, Ogg Vorbis and Opus files, untouched.
CONTROL
dpkg-deb --build --root-owner-group "$work/deb" "dist/$name.deb"

# Fedora. The requirements are listed by hand: rpm on Ubuntu cannot work them out.
cat > "$work/omamusic.spec" <<SPEC
Name: omamusic
Version: $package_version
Release: 1
Summary: Local lossless music player
License: GPL-3.0-only
URL: https://github.com/senbonhb/OmaMusic
AutoReqProv: no
Requires: alsa-lib, pipewire-libs, dbus-libs, libxcb, libxkbcommon, libxkbcommon-x11, libwayland-client, vulkan-loader, curl
Recommends: mesa-vulkan-drivers, xdg-desktop-portal, xdg-utils, ffmpeg-free
Obsoletes: oma-music < 3

%description
Plays your own FLAC, MP3, MP4, M4A, WAV, AIFF, Ogg Vorbis and Opus files, untouched.

%install
cp -a $tree/usr %{buildroot}/

%files
/usr/bin/omamusic
/usr/bin/omamusicd
/usr/share/applications/omamusic.desktop
/usr/share/icons/hicolor/*/apps/omamusic.*
/usr/share/omamusic
%doc /usr/share/doc/omamusic
%license /usr/share/licenses/omamusic
SPEC
rpmbuild -bb --quiet --define "_topdir $work/rpm" --define '_build_id_links none' \
  --define '__os_install_post %{nil}' --define 'debug_package %{nil}' "$work/omamusic.spec"
cp "$work"/rpm/RPMS/*/*.rpm "dist/$name.rpm"

# AppImage: carries the less common libraries; sound and graphics come from the system.
tool=$CARGO_TARGET_DIR/linuxdeploy-$linuxdeploy_tag
if [[ ! -x $tool ]]; then
  curl -fsSL -o "$tool.part" \
    "https://github.com/linuxdeploy/linuxdeploy/releases/download/$linuxdeploy_tag/linuxdeploy-$(uname -m).AppImage"
  echo "$linuxdeploy_sum  $tool.part" | sha256sum -c --quiet
  chmod +x "$tool.part"
  mv "$tool.part" "$tool"
fi
cp -a "$tree" "$work/AppDir"
# D-Bus and what it needs, which every system with a desktop has.
system_libraries=('libdbus-1.so*' 'libsystemd.so*' 'libgcrypt.so*' 'libcap.so*' 'liblz4.so*' 'liblzma.so*' 'libzstd.so*')
# It runs without FUSE this way, and leaves the already stripped binaries alone. D-Bus stays
# the system's: bundled, it drags in part of systemd, which then needs libraries left behind.
APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1 LDAI_OUTPUT="dist/$name.AppImage" "$tool" --appdir "$work/AppDir" \
  --executable "$work/AppDir/usr/bin/omamusic" --executable "$work/AppDir/usr/bin/omamusicd" \
  --desktop-file "$work/AppDir/usr/share/applications/omamusic.desktop" \
  --icon-file "$work/AppDir/usr/share/icons/hicolor/256x256/apps/omamusic.png" \
  "${system_libraries[@]/#/--exclude-library=}" --output appimage

# Arch.
tar -C "$tree" --owner=0 --group=0 -czf "dist/$name.tar.gz" usr
sum=$(sha256sum "dist/$name.tar.gz" | cut -d' ' -f1)
sed -e "s/^pkgver=.*/pkgver=$arch_version/" -e "s/^_tag=.*/_tag=v$version/" \
  -e "s/^sha256sums=.*/sha256sums=('$sum')/" packaging/arch/PKGBUILD > dist/PKGBUILD
(cd dist && sha256sum -- "$name".{deb,rpm,AppImage,tar.gz} PKGBUILD > SHA256SUMS)
ls -lh dist
