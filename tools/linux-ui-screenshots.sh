#!/bin/bash
# Takes every --demo view of the Linux settings window (squire --window, rust/crates/squire-gtk) as OUT/<view>.png.
# Sends nothing: --demo. A refactoring keeps these views identical: take them before and after, and with
# BEFORE=<the earlier OUT> each view also gets OUT/compare/<view>.png (left before, right now; needs ImageMagick).
# Usage: [BEFORE=DIR] tools/linux-ui-screenshots.sh [OUT] [VIEW ...]   (default OUT: linux/dist/ui-screenshots;
# default views: all below). Needs a desktop session and cargo with the GTK 4 + libadwaita dev packages.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/linux/dist/ui-screenshots}"
shift || true
# view name = the --screenshot arguments after PATH, words joined by '-'
VIEWS=("$@")
if [ ${#VIEWS[@]} -eq 0 ]; then
  VIEWS=(logo wheel side dpi sensor power "logo edit" "logo edit nobytes" "dpi edit" "sensor edit" "power edit"
         keyboard kb_light kb_profile kb_layout kb_power "keyboard edit" "keyboard edit rainbow"
         "keyboard edit raindrop" "keyboard edit perkey" firmware board)
fi
export PATH="$HOME/.cargo/bin:$PATH"

mkdir -p "$OUT"
(cd "$ROOT/rust" && cargo build -q -p squire-cli --features gui)
SQUIRE="$ROOT/rust/target/debug/squire"

for view in "${VIEWS[@]}"; do
  read -r -a words <<< "$view"
  name="$(IFS=-; echo "${words[*]}")"
  if ! "$SQUIRE" --window --demo --screenshot "$OUT/$name.png" "${words[@]}" 2>/dev/null; then
    echo "$view failed" >&2
    continue
  fi
  echo "$OUT/$name.png"
  if [ -n "${BEFORE:-}" ] && [ -f "$BEFORE/$name.png" ]; then
    mkdir -p "$OUT/compare"
    montage "$BEFORE/$name.png" "$OUT/$name.png" -tile 2x1 -geometry +8+8 -background '#808080' \
      -title "$view   (left before, right now)" "$OUT/compare/$name.png"
  fi
done
