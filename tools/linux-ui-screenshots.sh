#!/bin/bash
# Takes every --demo view of the Linux settings window twice, Python (linux/squire_settings.py) and Rust
# (squire --window, rust/crates/squire-gtk), and puts each pair side by side: OUT/<view>.png (left Python, right Rust),
# plus the single shots in OUT/python/ and OUT/rust/. A check for phase 9 of docs/rust-core.md (the Rust window
# replaces the Python one; it need not match pixel for pixel, but nothing may go missing). Sends nothing: --demo.
# Usage: tools/linux-ui-screenshots.sh [OUT] [VIEW ...]   (default OUT: linux/dist/ui-screenshots; default views:
# all below). Needs a desktop session, cargo, ImageMagick; builds squire_rust and squire (feature gui) when missing or old.
# Once phase 9 removes the Python window, the Rust shots alone remain.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/linux/dist/ui-screenshots}"
shift || true
# view name = the --screenshot arguments after PATH, words joined by '-'
VIEWS=("$@")
if [ ${#VIEWS[@]} -eq 0 ]; then
  VIEWS=(logo wheel side dpi sensor power "logo edit" "logo edit nobytes" keyboard kb_light kb_profile kb_layout
         kb_power firmware board)
fi
export PATH="$HOME/.cargo/bin:$PATH"

mkdir -p "$OUT/python" "$OUT/rust"
if ! ls "$ROOT"/squire_rust*.so >/dev/null 2>&1; then
  "$ROOT/rust/scripts/build-linux-py.sh" >/dev/null
fi
(cd "$ROOT/rust" && cargo build -q -p squire-cli --features gui)
GEAR="$ROOT/rust/target/debug/squire"

for view in "${VIEWS[@]}"; do
  read -r -a words <<< "$view"
  name="$(IFS=-; echo "${words[*]}")"
  python3 "$ROOT/linux/squire_settings.py" --demo --screenshot "$OUT/python/$name.png" "${words[@]}" 2>/dev/null \
    || echo "python: $view failed" >&2
  "$GEAR" --window --demo --screenshot "$OUT/rust/$name.png" "${words[@]}" 2>/dev/null \
    || echo "rust: $view failed" >&2
  if [ -f "$OUT/python/$name.png" ] && [ -f "$OUT/rust/$name.png" ]; then
    montage "$OUT/python/$name.png" "$OUT/rust/$name.png" -tile 2x1 -geometry +8+8 -background '#808080' \
      -title "$view   (left Python, right Rust)" "$OUT/$name.png"
    echo "$OUT/$name.png"
  fi
done
