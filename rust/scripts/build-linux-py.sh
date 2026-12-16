#!/bin/bash
# Builds squire_rust, the Python module (PyO3, abi3: any Python >= 3.10) that puts the Linux tray and settings window
# on the Rust core (crates/squire-py; docs/rust-core.md phase 7), for the machine it runs on.
# Usage: rust/scripts/build-linux-py.sh [DEST]   DEST: folder to copy it to (default: the repo root, next to
# squirelib, where squire.py, linux/squire_tray.py and linux/squire_settings.py find it). Prints the file's path.
# Needs the toolchain from rust/rust-toolchain.toml. Without the module squirelib falls back to its Python core.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
DEST="${1:-$(dirname "$RUST")}"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$RUST"

# An extension module: Python's symbols come from the interpreter that loads it. Without this PyO3 links the
# build machine's libpython3.x.so, and the module would load only where that same Python is installed.
PYO3_BUILD_EXTENSION_MODULE=1 cargo build --locked -q -p squire-py --features python --release
if readelf -d target/release/libsquire_rust.so | grep -q 'NEEDED.*libpython'; then
  echo "libsquire_rust.so links libpython: it would not load with another Python" >&2
  exit 1
fi
mkdir -p "$DEST"
install -m 0644 target/release/libsquire_rust.so "$DEST/squire_rust.abi3.so"
echo "$DEST/squire_rust.abi3.so"
