#!/bin/bash
# Adds the SwiftBar menu bar plugin, which runs the `squire` command line tool (Rust). The tool comes from
# Squire.app (~/Applications or /Applications, Contents/Helpers/squire; the plugin follows app updates), or with
# --build (or without the app) is built from this checkout with cargo into
# ~/Library/Application Support/squire-gear/bin/squire.
# Usage: ./install.sh [--build] [SwiftBar-plugin-folder]
set -euo pipefail

if [ "$(uname -s)" = Linux ]; then
  exec "$(dirname "$0")/linux/install.sh" "$@"
fi

HERE="$(cd "$(dirname "$0")" && pwd)"
APP_DIR="$HOME/Library/Application Support/squire-gear"   # also the state folder: never removed
BUILD=0
PLUGIN_DIR=""
for arg in "$@"; do
  case "$arg" in
    --build) BUILD=1 ;;
    -*) echo "Unknown option: $arg" >&2; exit 2 ;;
    *) PLUGIN_DIR="$arg" ;;
  esac
done

if [ -z "$PLUGIN_DIR" ]; then
  PLUGIN_DIR="$(defaults read com.ameba.SwiftBar PluginDirectory 2>/dev/null || true)"
elif [ ! -d "$PLUGIN_DIR" ]; then
  echo "→ Creating plugin folder: $PLUGIN_DIR"
  mkdir -p "$PLUGIN_DIR"
fi

CLI=""
if [ "$BUILD" = 0 ]; then
  for app in "$HOME/Applications/Squire.app" "/Applications/Squire.app"; do
    if [ -x "$app/Contents/Helpers/squire" ]; then
      CLI="$app/Contents/Helpers/squire"
      break
    fi
  done
fi
if [ -z "$CLI" ]; then
  if ! command -v cargo >/dev/null 2>&1 && [ ! -x "$HOME/.cargo/bin/cargo" ]; then
    echo "Squire.app not found and no cargo to build the command line tool." >&2
    echo "Install Squire.app (https://github.com/phifogg/squire-gear/releases) or rustup (https://rustup.rs)." >&2
    exit 1
  fi
  echo "→ Building the command line tool from this checkout"
  SQUIRE_BUILD="$("$HERE/tools/build-id.sh")" "$HERE/rust/scripts/build-macos-cli.sh"
  mkdir -p "$APP_DIR/bin"
  install -m 0755 "$HERE/rust/target/macos-cli/squire" "$APP_DIR/bin/squire"
  CLI="$APP_DIR/bin/squire"
fi
echo "→ Command line tool: $CLI ($("$CLI" --version))"

if [ -n "$PLUGIN_DIR" ] && [ -d "$PLUGIN_DIR" ]; then
  PLUGIN="$PLUGIN_DIR/squire-gear.5m.sh"
  VERSION="$(sed -n 's/^__version__ = "\(.*\)"/\1/p' "$HERE/squire.py")"
  cat > "$PLUGIN" <<EOF
#!/bin/bash
# <xbar.title>Squire</xbar.title>
# <xbar.version>v$VERSION</xbar.version>
# <xbar.author>Daniel Draes</xbar.author>
# <xbar.author.github>phifogg</xbar.author.github>
# <xbar.desc>Battery level and charging state of ASUS ROG Falchion RX Low Profile and Keris II Origin (Omni receiver), read-only.</xbar.desc>
# <xbar.abouturl>https://github.com/phifogg/squire-gear</xbar.abouturl>
CLI="$CLI"
if [ ! -x "\$CLI" ]; then
  echo "⚠︎ Squire"
  echo "---"
  echo "Command line tool not found: \$CLI"
  echo "Run install.sh again"
  exit 0
fi
exec "\$CLI" --swiftbar --notify
EOF
  chmod 0755 "$PLUGIN"
  echo "→ SwiftBar plugin: $PLUGIN"
  if [ -e "$PLUGIN_DIR/rog-battery.5m.sh" ]; then
    echo "→ Note: old version found. Remove it with:"
    echo "    rm \"$PLUGIN_DIR/rog-battery.5m.sh\""
    echo "    rm -r \"$HOME/Library/Application Support/rog-battery\""
  fi
else
  echo "→ No SwiftBar plugin folder found. Later run: ./install.sh \"<plugin-folder>\""
fi

# Up to 0.8.0 the plugin ran a Python copy with its own venv; the state files next to it stay.
old=()
for f in venv squire.py squirelib devices.json BUILD; do
  [ -e "$APP_DIR/$f" ] && old+=("\"$APP_DIR/$f\"")
done
if [ "${#old[@]}" -gt 0 ]; then
  echo "→ Note: the Python version is no longer used. Remove it with:"
  echo "    rm -r ${old[*]}"
fi

echo
echo "Test:"
echo "  \"$CLI\" --list"
echo "  \"$CLI\" --debug"
