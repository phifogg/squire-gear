#!/bin/bash
# Builds the Linux packages from linux/packaging/nfpm.yaml (one config for both), per architecture, because
# /usr/bin/squire is a Rust binary (the CLI with the tray and window built in, feature gui):
#   linux/dist/squire-gear_<version>-1_<amd64|arm64>.deb      (+ .sha256)
#   linux/dist/squire-gear-<version>-1.<x86_64|aarch64>.rpm   (+ .sha256)
# Needs nfpm (https://nfpm.goreleaser.com/install/) and, unless SQUIRE_BIN is given, rustup plus the GTK 4 and
# libadwaita (>= 1.4) dev packages (the binary is built here for this machine). Usage: linux/build-packages.sh [deb|rpm ...]
# SQUIRE_BIN + ARCH (CI): pack a binary built elsewhere, e.g. SQUIRE_BIN=bins/arm64/squire ARCH=arm64.
# Every build that is not a release carries a build id as semver build metadata, in the package version and in
# `squire --version` and the About window (SQUIRE_BUILD, when this script builds the binary): BUILD_SUFFIX if set
# (CI: pr<N>.<date>.<sha7> for pull requests, empty for a release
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
  (cd rust && SQUIRE_BUILD="$BUILD_ID" cargo build --locked --release -q -p squire-cli --features gui)
  SQUIRE_BIN=rust/target/release/squire
  case "$(uname -m)" in
    x86_64) ARCH=amd64 ;;
    aarch64|arm64) ARCH=arm64 ;;
    *) echo "unsupported architecture: $(uname -m)"; exit 1 ;;
  esac
fi
: "${ARCH:?ARCH (amd64 or arm64) is needed with SQUIRE_BIN}"
export ARCH
mkdir -p rust/target/package
install -m 0755 "$SQUIRE_BIN" rust/target/package/squire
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
