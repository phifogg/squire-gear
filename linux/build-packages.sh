#!/bin/bash
# Builds the Linux packages from linux/packaging/nfpm.yaml (one config for both), per architecture, because
# /usr/bin/squire is the Rust CLI:
#   linux/dist/squire-gear_<version>-1_<amd64|arm64>.deb      (+ .sha256)
#   linux/dist/squire-gear-<version>-1.<x86_64|aarch64>.rpm   (+ .sha256)
# Needs nfpm (https://nfpm.goreleaser.com/install/) and, unless SQUIRE_BIN is given, rustup (the CLI is built here
# for this machine). Usage: linux/build-packages.sh [deb|rpm ...]
# SQUIRE_BIN + ARCH (CI): pack a binary built elsewhere, e.g. SQUIRE_BIN=bins/arm64/squire ARCH=arm64.
# BUILD_SUFFIX (optional, set by CI for pull requests) is appended as semver build metadata:
#   0.2.1+pr4.20261112.d293e5d -> squire-gear_0.2.1+pr4.20261112.d293e5d-1_amd64.deb
# KEEP_DIST=1 keeps linux/dist (CI packs amd64, then arm64 into the same folder).
set -euo pipefail

cd "$(dirname "$0")/.."
if ! command -v nfpm >/dev/null; then
  echo "nfpm not found. Install it from https://nfpm.goreleaser.com/install/"
  exit 1
fi

VERSION="$(sed -n 's/^__version__ = "\(.*\)"/\1/p' squire.py)"
[ -z "${BUILD_SUFFIX:-}" ] || VERSION="$VERSION+$BUILD_SUFFIX"
export VERSION
PACKAGERS=("$@")
[ ${#PACKAGERS[@]} -gt 0 ] || PACKAGERS=(deb rpm)

if [ -z "${SQUIRE_BIN:-}" ]; then
  (cd rust && cargo build --locked --release -q -p squire-cli)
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
