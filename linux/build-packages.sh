#!/bin/bash
# Builds the Linux packages from linux/packaging/nfpm.yaml (one config for both), per architecture, because
# /usr/bin/squire is the Rust CLI and /usr/share/squire-gear/squire_rust.abi3.so the Rust core of tray and window:
#   linux/dist/squire-gear_<version>-1_<amd64|arm64>.deb      (+ .sha256)
#   linux/dist/squire-gear-<version>-1.<x86_64|aarch64>.rpm   (+ .sha256)
# Needs nfpm (https://nfpm.goreleaser.com/install/) and, unless SQUIRE_BIN is given, rustup (the CLI and the module
# are built here for this machine). Usage: linux/build-packages.sh [deb|rpm ...]
# SQUIRE_BIN + SQUIRE_PY + ARCH (CI): pack a CLI and module built elsewhere, e.g. SQUIRE_BIN=bins/arm64/squire
# SQUIRE_PY=bins/arm64/libsquire_rust.so ARCH=arm64.
# Every build that is not a release carries a build id as semver build metadata, in the package version, in
# `squire --version` (SQUIRE_BUILD, when this script builds the CLI) and in BUILD next to squire.py (the tray and
# window's --version and About): BUILD_SUFFIX if set (CI: pr<N>.<date>.<sha7> for pull requests, empty for a release
# tag; the CLI built with the same SQUIRE_BUILD), else tools/build-id.sh (<branch>.<date>.<sha7>[.dirty]; nothing at the release tag):
#   0.7.0+main.20261216.d377f95 -> squire-gear_0.7.0+main.20261216.d377f95-1_amd64.deb
# KEEP_DIST=1 keeps linux/dist (CI packs amd64, then arm64 into the same folder).
set -euo pipefail

cd "$(dirname "$0")/.."
if ! command -v nfpm >/dev/null; then
  echo "nfpm not found. Install it from https://nfpm.goreleaser.com/install/"
  exit 1
fi

VERSION="$(sed -n 's/^__version__ = "\(.*\)"/\1/p' squire.py)"
BUILD_ID="${BUILD_SUFFIX-$(tools/build-id.sh)}"   # set but empty (CI on a release tag) = none
[ -z "$BUILD_ID" ] || VERSION="$VERSION+$BUILD_ID"
export VERSION
echo "version: $VERSION"
PACKAGERS=("$@")
[ ${#PACKAGERS[@]} -gt 0 ] || PACKAGERS=(deb rpm)

if [ -z "${SQUIRE_BIN:-}" ]; then
  # PYO3_BUILD_EXTENSION_MODULE: the module takes Python's symbols from the python3 that loads it (no libpython link)
  (cd rust && SQUIRE_BUILD="$BUILD_ID" PYO3_BUILD_EXTENSION_MODULE=1 cargo build --locked --release -q -p squire-cli -p squire-py --features squire-py/python)
  SQUIRE_BIN=rust/target/release/squire
  SQUIRE_PY=rust/target/release/libsquire_rust.so
  case "$(uname -m)" in
    x86_64) ARCH=amd64 ;;
    aarch64|arm64) ARCH=arm64 ;;
    *) echo "unsupported architecture: $(uname -m)"; exit 1 ;;
  esac
fi
: "${ARCH:?ARCH (amd64 or arm64) is needed with SQUIRE_BIN}"
: "${SQUIRE_PY:?SQUIRE_PY (libsquire_rust.so of the same architecture) is needed with SQUIRE_BIN}"
export ARCH
mkdir -p rust/target/package
install -m 0755 "$SQUIRE_BIN" rust/target/package/squire
install -m 0644 "$SQUIRE_PY" rust/target/package/squire_rust.abi3.so
printf '%s\n' "$BUILD_ID" > rust/target/package/BUILD    # squirelib/build.py: empty = a release
# the CLI must say the package's version (CI builds it in another job with the same SQUIRE_BUILD); checked where
# it runs (the other architecture's binary does not)
if said="$("$SQUIRE_BIN" --version 2>/dev/null)" && [ "$said" != "squire $VERSION" ]; then
  echo "$SQUIRE_BIN --version says '$said', the package is $VERSION"
  exit 1
fi

[ -n "${KEEP_DIST:-}" ] || rm -rf linux/dist
mkdir -p linux/dist
for packager in "${PACKAGERS[@]}"; do
  nfpm package --config linux/packaging/nfpm.yaml --packager "$packager" --target linux/dist/
done

cd linux/dist
for file in squire-gear*; do
  case "$file" in *.sha256) continue ;; esac
  sha256sum "$file" > "$file.sha256"
done
ls -l
