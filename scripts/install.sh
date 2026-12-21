#!/usr/bin/env bash
# Builds OmaMusic and installs it for the current user (no sudo).
# Uninstall: rm ~/.local/bin/omamusic{,d,ctl} ~/.local/share/applications/omamusic.desktop \
#   ~/.local/share/icons/hicolor/256x256/apps/omamusic.png
# Dropdown: omarchy plugin remove senbon.omamusic
set -euo pipefail
cd "$(dirname "$0")/.."

# Only this project's Node: leave the user's other mise tools alone.
mise install node
(cd apps/desktop && export MISE_EXEC_AUTO_INSTALL=false &&
  mise exec -- npm ci --no-fund --no-audit && mise exec -- npm run build)
cargo build --release

for bin in omamusic omamusicd omamusicctl; do
  install -Dm755 "target/release/$bin" "$HOME/.local/bin/$bin"
done
install -Dm644 apps/desktop/src-tauri/icons/icon.png \
  "$HOME/.local/share/icons/hicolor/256x256/apps/omamusic.png"
install -Dm644 apps/desktop/src-tauri/icons/icon.svg \
  "$HOME/.local/share/icons/hicolor/scalable/apps/omamusic.svg"
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/omamusic.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=OmaMusic
Comment=Local lossless music player
Exec=$HOME/.local/bin/omamusic
Icon=omamusic
Categories=AudioVideo;Audio;Player;
Terminal=false
DESKTOP
# Omarchy bar dropdown: a real copy, since plugin folders may not contain symlinks.
if command -v omarchy >/dev/null; then
  plugin=$HOME/.config/omarchy/plugins/senbon.omamusic
  rm -rf "$plugin"
  mkdir -p "$plugin"
  cp -r omarchy-plugin/. "$plugin/"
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
