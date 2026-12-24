# Installing OmaMusic

OmaMusic currently runs on 64-bit Intel/AMD Linux.

| System | How to install |
| --- | --- |
| Arch-based | `makepkg -si` with the release `PKGBUILD` |
| Ubuntu 24.04+, Debian 13+ | `.deb` |
| Fedora | `.rpm` |
| Other distributions | AppImage |

## What it needs

A GPU driver with Vulkan support. Desktop installs normally have one; in a virtual machine, or if
the window does not appear, install `mesa-vulkan-drivers` (Debian, Ubuntu, Fedora) or the Vulkan
driver for your card (Arch). Started from a terminal, OmaMusic says so when this is what is
missing.

## Upgrading from 2.x

Quit OmaMusic first (tray menu or bar dropdown), then install as below. Your library, playlists
and settings are kept. The `.deb` and `.rpm` replace the old `oma-music` package.

## Ubuntu, Debian, Fedora and others

Download a package from the [releases page](https://github.com/senbonhb/OmaMusic/releases):

```bash
sudo apt install ./omamusic-linux-x86_64.deb       # Ubuntu, Debian
sudo dnf install ./omamusic-linux-x86_64.rpm       # Fedora
chmod +x omamusic-linux-x86_64.AppImage && ./omamusic-linux-x86_64.AppImage   # anything else
```

Releases up to v1.1.1 use older file names, such as `OmaMusic_1.1.0_amd64.deb`.

The AppImage still needs the system's PipeWire, ALSA, D-Bus and Vulkan libraries. On GNOME, the tray
needs the AppIndicator extension.

## Arch-based

First update the whole system, so the dependencies are not installed on top of older graphics
libraries:

```bash
sudo pacman -Syu
```

Then download `PKGBUILD` from the
[latest release](https://github.com/senbonhb/OmaMusic/releases/latest) into an empty folder,
and in that folder run:

```bash
makepkg -si                                        # system package, with its dependencies
```

It downloads the release's built program, so nothing is compiled. It needs `base-devel`.

## From source

It needs Rust 1.100+, `clang`, `cmake`, `pkgconf` and these libraries (Arch names):

```bash
sudo pacman -S --needed clang cmake pkgconf alsa-lib libpipewire dbus libxcb libxkbcommon \
  libxkbcommon-x11 wayland vulkan-icd-loader
```

To build and install for the current user only (no sudo), run this from the top of the checkout:

```bash
./scripts/install.sh                               # installs to ~/.local
```

### Run without installing

```bash
cargo build --release && cargo run --release -p omamusic
```

## Omarchy bar dropdown (optional)

With a system package (not the AppImage), add it for your user:

```bash
mkdir -p ~/.config/omarchy/plugins
cp -rT /usr/share/omamusic/omarchy-plugin ~/.config/omarchy/plugins/senbon.omamusic
omarchy bar put senbon.omamusic --section right
omarchy restart shell
```

## Native sample rates

To let PipeWire switch to each song's sample rate, copy the config once. From a system
package:

```bash
mkdir -p ~/.config/pipewire/pipewire.conf.d
cp /usr/share/omamusic/omamusic-rates.conf ~/.config/pipewire/pipewire.conf.d/
systemctl --user restart pipewire pipewire-pulse
```

From a source checkout, copy `packaging/pipewire/omamusic-rates.conf` instead. The AppImage
does not include it.
