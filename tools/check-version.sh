#!/bin/sh
# One product version everywhere (the checks test_version.py made until phase 9): rust/Cargo.toml [workspace.package]
# (tools/version.sh), every crate's entry in rust/Cargo.lock, macos/project.yml MARKETING_VERSION and the Linux
# metainfo's newest <release>; semver; a pre-release is a type="development" release in the metainfo; every crate
# inherits version and rust-version; rust-toolchain.toml's release is the MSRV. Prints what differs, exit 1.
# Run by tools/bump-version.sh, CI and release.yml (which also compares the tag).
set -eu
cd "$(dirname "$0")/.."
METAINFO=linux/packaging/io.github.phifogg.Squire.metainfo.xml
fail=0
bad() { echo "check-version: $*" >&2; fail=1; }

version="$(tools/version.sh)"
[ -n "$version" ] || { echo "check-version: no version in rust/Cargo.toml [workspace.package]" >&2; exit 1; }
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$' \
  || bad "$version is not X.Y.Z or X.Y.Z-pre (tags are v<version>, Cargo and nfpm need semver)"

mac="$(sed -n 's/^    MARKETING_VERSION: "\(.*\)"$/\1/p' macos/project.yml)"
[ "$mac" = "$version" ] || bad "macos/project.yml MARKETING_VERSION is '$mac', rust/Cargo.toml says $version"

release="$(grep -m 1 '<release ' "$METAINFO")"
meta="$(echo "$release" | sed -n 's/.*version="\([^"]*\)".*/\1/p')"
[ "$meta" = "$version" ] || bad "$METAINFO: newest <release> is '$meta', rust/Cargo.toml says $version"
case "$version" in
  *-*) echo "$release" | grep -q 'type="development"' || bad "pre-release $version must be type=\"development\" in $METAINFO" ;;
  *) echo "$release" | grep -q 'type="development"' && bad "release $version must not be type=\"development\" in $METAINFO" ;;
esac

channel="$(sed -n 's/^channel = "\([0-9]*\.[0-9]*\)\.[0-9]*"$/\1/p' rust/rust-toolchain.toml)"
msrv="$(sed -n 's/^rust-version = "\(.*\)"$/\1/p' rust/Cargo.toml)"
[ -n "$channel" ] && [ "$channel" = "$msrv" ] || bad "rust-toolchain.toml's release ($channel) is not rust-version ($msrv)"

members="$(sed -n 's/^members = \[\(.*\)\]$/\1/p' rust/Cargo.toml | tr -d '" ' | tr ',' ' ')"
for member in $members; do
  manifest="rust/$member/Cargo.toml"
  grep -qx 'version.workspace = true' "$manifest" || bad "$manifest does not inherit the version"
  grep -q '^version = ' "$manifest" && bad "$manifest states its own version"
  grep -qx 'rust-version.workspace = true' "$manifest" || bad "$manifest does not inherit rust-version"
  name="$(sed -n 's/^name = "\(.*\)"$/\1/p' "$manifest" | head -n 1)"
  locked="$(sed -n "/^name = \"$name\"\$/{n;s/^version = \"\(.*\)\"\$/\1/p;}" rust/Cargo.lock)"
  [ "$locked" = "$version" ] || bad "rust/Cargo.lock has $name $locked, not $version"
done

[ "$fail" = 0 ] && echo "version $version: the same everywhere"
exit "$fail"
