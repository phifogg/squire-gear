#!/usr/bin/env bash
# Phase 5 hardware check (temporary, removed once the Rust CLI is confirmed on every platform): every write of the Rust CLI once, unsaved (RAM only), each followed by the write that
# restores the value read before; then one --save per device with the value the device already has.
# The mouse restore values are the owner's settings of 2026-12-09 (shown below); check them first.
# "ok" = written, read back and matching. Usage: write-check.sh [mouse|keyboard|all] (default all)
set -u
R="${SQUIRE:-$(cd "$(dirname "$0")/.." && pwd)/rust/target/release/squire}"
what="${1:-all}"
step() { printf '\n$ squire %s\n' "$*"; "$R" "$@"; echo "exit $?"; }

if [[ $what == mouse || $what == all ]]; then
  echo "== mouse (now: logo static 80 % #ff0000, power 3 min / 20 %, snapping on, tuning 0, 500 Hz,"
  echo "   DPI 800/1600/*2000/3200, 4 stages, lift-off high, surface Balteus Qi 0b)"
  step --set-led logo --mode breathing --brightness 50 --color '#00ff00'
  step --set-led logo --mode static --brightness 80 --color '#ff0000'
  step --set-power 5 30
  step --set-power 3 20
  step --set-angle-snapping off
  step --set-angle-snapping on
  step --set-angle-tuning 5
  step --set-angle-tuning 0
  step --set-polling 1000
  step --set-polling 500
  step --set-dpi 1 900
  step --set-dpi 1 800
  step --set-dpi-stage 1
  step --set-dpi-stage 3
  step --set-dpi-count 3
  step --set-dpi-count 4
  step --set-liftoff low            # reads 12 06 first, keeps the surface
  step --set-liftoff high
  step --set-surface 01             # keeps the lift-off
  step --set-surface 0b
  echo "== mouse save (same value): expect 'saved in the mouse (50 03)'"
  step --set-power 3 20 --save
fi

if [[ $what == keyboard || $what == all ]]; then
  echo "== keyboard (must be on the Omni or the cable, not Bluetooth)"
  json=$("$R" --keyboard-settings --json) || exit 1
  read -r status sleep warn profile < <(python3 -c 'import json,sys; s=json.load(sys.stdin)
print(s["status"], "never" if s["sleep_minutes"] is None else s["sleep_minutes"], s["low_warning"] or "never", s["profile"])' <<<"$json")
  [[ $status == ok ]] || { echo "keyboard: $status"; exit 1; }
  echo "   now: sleep $sleep, warning $warn, profile $profile"
  step --set-kb-sleep 10
  step --set-kb-sleep "$sleep"
  step --set-kb-warning 40
  step --set-kb-warning "$warn"
  step --set-kb-light static --brightness 60 --color '#00ff00'
  step --set-kb-light rainbow --gradient sunset --direction down-left   # three chunks, the Omni chunk repeat path
  step --set-kb-light quicksand --color-mode random --direction up       # two chunks
  step --set-kb-keys 01=ff0000,0a=00ff00                                 # per-key, c0 81 -> c0 82
  echo "== keyboard save (same value): expect 'saved (keyboard 50 55)'"
  step --set-kb-warning "$warn" --save
  echo
  echo "The lighting is unsaved: switch the keyboard off and on (or pick its profile again) to get the saved one back."
fi
