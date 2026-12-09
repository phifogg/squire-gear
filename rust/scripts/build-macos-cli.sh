#!/bin/bash
# Builds the `squire` command line tool for the Mac as one universal binary (arm64 + x86_64), shipped inside the app
# at Squire.app/Contents/Helpers/squire (macos/scripts/build-release.sh copies and signs it there). Not in
# Contents/MacOS: "squire" and the app's own "Squire" are the same name on a case-insensitive disk.
# Output: rust/target/macos-cli/squire. Usage: rust/scripts/build-macos-cli.sh
# Needs the toolchain from rust/rust-toolchain.toml; the two Apple targets are added on first use.
set -euo pipefail

RUST="$(cd "$(dirname "$0")/.." && pwd)"
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)
export PATH="$HOME/.cargo/bin:$PATH"
cd "$RUST"

installed="$(rustup target list --installed)"
for t in "${TARGETS[@]}"; do
  grep -qx "$t" <<<"$installed" || rustup target add "$t"
done
for t in "${TARGETS[@]}"; do
  cargo build --locked -q -p squire-cli --release --target "$t"
done

mkdir -p target/macos-cli
lipo -create -output target/macos-cli/squire \
  "target/${TARGETS[0]}/release/squire" "target/${TARGETS[1]}/release/squire"
echo "→ squire CLI ($(lipo -archs target/macos-cli/squire)): $RUST/target/macos-cli/squire"
