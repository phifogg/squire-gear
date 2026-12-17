#!/bin/sh
# Prints the product version: rust/Cargo.toml [workspace.package] version, where it is stated first (every crate,
# macos/project.yml's MARKETING_VERSION and the Linux metainfo's newest <release> equal it: tools/check-version.sh).
# Used by tools/build-id.sh, linux/build-packages.sh, install.sh (SwiftBar) and release.yml.
set -eu
cd "$(dirname "$0")/.."
sed -n '/^\[workspace\.package\]$/{n;s/^version = "\(.*\)"$/\1/p;}' rust/Cargo.toml
