#!/bin/bash
# Installs Squire for the current user on Linux (tested on Ubuntu 26.04, GNOME):
#   ~/.local/bin/squire               the one binary: the command line tool (--json, --list, --debug, ...) with the
#                                     top bar app and settings window built in (squire --app | --tray | --window)
#   ~/.local/share/squire-gear/icons/ the top bar icon
#   ~/.local/share/applications/      the "Squire" launcher (io.github.phifogg.Squire.desktop = the app id)
#   /etc/udev/rules.d/70-squire-gear.rules   access to the vendor HID interfaces (asks before using sudo)
# Needs a Rust toolchain (rustup: https://rustup.rs) and the GTK 4 and libadwaita (>= 1.4) dev packages: the binary
# is built here. Without them, install the .deb / .rpm from the releases instead.
# Usage: ./linux/install.sh [--no-udev] [--no-start]
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(dirname "$HERE")"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$DATA/squire-gear"
BIN_DIR="$HOME/.local/bin"
RULE=/etc/udev/rules.d/70-squire-gear.rules
DO_UDEV=1
DO_START=1
for arg in "$@"; do
  case "$arg" in
    --no-udev) DO_UDEV=0 ;;
    --no-start) DO_START=0 ;;
    *) echo "Unknown option: $arg"; exit 2 ;;
  esac
done

# Build dependencies (Ubuntu / Debian names; Fedora: gtk4-devel libadwaita-devel)
missing=()
command -v pkg-config >/dev/null || missing+=(pkg-config)
if command -v pkg-config >/dev/null; then
  pkg-config --exists gtk4 || missing+=(libgtk-4-dev)
  pkg-config --atleast-version=1.4 libadwaita-1 || missing+=("libadwaita-1-dev (>= 1.4)")
fi
if [ ${#missing[@]} -gt 0 ]; then
  echo "→ Missing packages: ${missing[*]}"
  echo "    sudo apt install pkg-config libgtk-4-dev libadwaita-1-dev"
  echo "  libadwaita 1.4 or newer: Ubuntu 24.04, Debian 13, Fedora and newer."
  exit 1
fi
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo >/dev/null; then
  echo "→ cargo not found: Squire is built from source with Rust."
  echo "    Install rustup (https://rustup.rs), or install the .deb / .rpm from"
  echo "    https://github.com/phifogg/squire-gear/releases instead."
  exit 1
fi

if dpkg -S /usr/bin/squire >/dev/null 2>&1 || rpm -qf /usr/bin/squire >/dev/null 2>&1; then
  echo "→ Note: the squire-gear package is installed too. Use one or the other, not both"
  echo "  (remove the package: sudo apt remove squire-gear, or sudo dnf remove squire-gear)."
fi

echo "→ Building Squire (the command line tool with the top bar app and window)"
BUILD_ID="$("$REPO/tools/build-id.sh")"   # --version and About show 0.10.0+<id>
(cd "$REPO/rust" && SQUIRE_BUILD="$BUILD_ID" cargo build --locked --release -q -p squire-cli --features gui)
mkdir -p "$BIN_DIR" "$DATA/applications"
install -m 0755 "$REPO/rust/target/release/squire" "$BIN_DIR/squire"
# 0.9 and older: the Python tray and window with their module, the build id file and their launchers
rm -rf "$APP_DIR/squirelib" "$APP_DIR/settings" "$APP_DIR/__pycache__"
rm -f "$APP_DIR"/squire*.py "$APP_DIR"/squire_rust*.so "$APP_DIR/BUILD" "$APP_DIR/devices.json"
rm -f "$DATA/applications/squire-gear.desktop" "$DATA/applications/io.github.phifogg.Squire.Settings.desktop"
install -D -m 0644 "$HERE/icons/squire-gear-symbolic.svg" "$APP_DIR/icons/squire-gear-symbolic.svg"

for size in 32 64 128 256 512; do
  icon="$REPO/macos/App/Assets.xcassets/AppIcon.appiconset/icon_$size.png"
  [ -f "$icon" ] || continue
  install -D -m 0644 "$icon" "$DATA/icons/hicolor/${size}x${size}/apps/squire-gear.png"
done
gtk-update-icon-cache -q -t "$DATA/icons/hicolor" 2>/dev/null || true

sed "s|^Exec=squire |Exec=\"$BIN_DIR/squire\" |" "$HERE/packaging/io.github.phifogg.Squire.desktop" \
  > "$DATA/applications/io.github.phifogg.Squire.desktop"
update-desktop-database -q "$DATA/applications" 2>/dev/null || true
install -D -m 0644 "$HERE/packaging/io.github.phifogg.Squire.metainfo.xml" \
  "$DATA/metainfo/io.github.phifogg.Squire.metainfo.xml"

# An existing autostart entry (0.9: the Python tray) now starts this binary's tray
AUTOSTART="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/squire-gear.desktop"
if [ -f "$AUTOSTART" ]; then
  sed -i "s|^Exec=.*|Exec=\"$BIN_DIR/squire\" --tray|" "$AUTOSTART"
fi

if [ "$DO_UDEV" = 1 ]; then
  if cmp -s "$HERE/70-squire-gear.rules" "$RULE"; then
    echo "→ udev rule already installed: $RULE"
  else
    echo
    echo "Squire needs a udev rule so it can read the battery without root. It grants the logged-in"
    echo "user access to the vendor interfaces of the Omni receiver and the wired devices only:"
    echo "  $RULE"
    read -r -p "Install it now with sudo? [Y/n] " answer
    if [[ ! "$answer" =~ ^[Nn] ]]; then
      sudo install -m 0644 "$HERE/70-squire-gear.rules" "$RULE"
      sudo udevadm control --reload-rules
      sudo udevadm trigger --subsystem-match=hidraw --action=change
      echo "→ udev rule installed. Re-plug the receiver if Squire still reports 'No access'."
    else
      echo "→ Skipped. Later: sudo install -m 0644 \"$HERE/70-squire-gear.rules\" $RULE"
    fi
  fi
fi

case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "→ Note: $BIN_DIR is not in PATH; the command line tool is $BIN_DIR/squire" ;;
esac

if [ "$DO_START" = 1 ] && [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
  pkill -f "python3 .*squire_(tray|settings)\.py" 2>/dev/null || true   # 0.9's apps
  pkill -x squire-gear 2>/dev/null || true
  pkill -f "squire --(app|tray|window)" 2>/dev/null || true
  sleep 0.5
  # setsid: keep running after this terminal closes
  setsid "$BIN_DIR/squire" --tray >/dev/null 2>&1 < /dev/null &
  echo "→ Squire started. Look for the shield with both batteries in the top bar."
  echo "  Turn on 'Launch at login' in its menu to start it automatically."
fi

echo
echo "Test:"
echo "  $BIN_DIR/squire --list    # sends nothing"
echo "  $BIN_DIR/squire --debug   # read-only battery queries, raw replies"
