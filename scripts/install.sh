#!/usr/bin/env bash
# Builds OmaMusic and installs it for the current user (no sudo).
# Uninstall: rm ~/.local/bin/omamusic{,d} ~/.local/share/applications/omamusic.desktop \
#   ~/.local/share/icons/hicolor/256x256/apps/omamusic.png
# Dropdown: omarchy plugin remove senbon.omamusic
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --locked --release

for bin in omamusic omamusicd; do
  install -Dm755 "target/release/$bin" "$HOME/.local/bin/$bin"
done
install -Dm644 assets/icons/icon.png \
  "$HOME/.local/share/icons/hicolor/256x256/apps/omamusic.png"
install -Dm644 assets/icons/icon.svg \
  "$HOME/.local/share/icons/hicolor/scalable/apps/omamusic.svg"
mkdir -p "$HOME/.local/share/applications"
# The launcher may not have ~/.local/bin on its PATH.
sed "s|^Exec=.*|Exec=$HOME/.local/bin/omamusic|" packaging/linux/omamusic.desktop \
  > "$HOME/.local/share/applications/omamusic.desktop"
# Omarchy bar dropdown: a real copy, since plugin folders may not contain symlinks.
if command -v omarchy >/dev/null; then
  plugin=$HOME/.config/omarchy/plugins/senbon.omamusic
  rm -rf "$plugin"
  mkdir -p "$plugin"
  cp -r plugin/. "$plugin/"
  omarchy plugin validate "$plugin"
  echo "Dropdown installed. First time: omarchy bar put senbon.omamusic --section right"
  echo "After an update: omarchy restart shell"
fi

echo "Installed. Open OmaMusic from the app launcher."

# /usr/bin usually comes before ~/.local/bin, so an older package would win in a terminal.
if [[ -x /usr/bin/omamusic ]]; then
  echo "Warning: a system package is also installed: $(pacman -Q omamusic 2>/dev/null || echo /usr/bin/omamusic)"
  echo "Remove it with: sudo pacman -R omamusic"
fi
