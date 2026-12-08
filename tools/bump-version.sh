#!/bin/sh
# Sets the product version everywhere it is stated, then runs the check (test_version.py):
#   squire.py __version__, macos/project.yml MARKETING_VERSION, rust/Cargo.toml [workspace.package] + Cargo.lock,
#   and a new <release> on top of the Linux metainfo (App Center data). A pre-release (X.Y.Z-alpha, -beta.2)
#   is a type="development" release there, and the next version replaces it instead of stacking on top.
# Usage: tools/bump-version.sh X.Y.Z[-pre] [YYYY-MM-DD]     (date of the release, default today)
# Changes files only; commit, tag and release stay manual (see CLAUDE.md, Release).
set -eu

VERSION="${1:-}"
DATE="${2:-$(date +%Y-%m-%d)}"
echo "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$' || { echo "usage: $0 X.Y.Z[-pre] [YYYY-MM-DD]" >&2; exit 2; }
echo "$DATE" | grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}$' || { echo "date must be YYYY-MM-DD: $DATE" >&2; exit 2; }

cd "$(dirname "$0")/.."
METAINFO=linux/packaging/io.github.phifogg.Squire.metainfo.xml

# perl -pi behaves the same on macOS and Linux (sed -i does not).
V="$VERSION" perl -pi -e 's/^__version__ = ".*"$/__version__ = "$ENV{V}"/' squire.py
V="$VERSION" perl -pi -e 's/^    MARKETING_VERSION: ".*"$/    MARKETING_VERSION: "$ENV{V}"/' macos/project.yml
V="$VERSION" perl -0pi -e 's/^\[workspace\.package\]\nversion = ".*"$/[workspace.package]\nversion = "$ENV{V}"/m' \
  rust/Cargo.toml
# Every workspace crate inherits that version; Cargo.lock records it per crate (cargo test --locked needs it).
for manifest in rust/crates/*/Cargo.toml; do
  name="$(sed -n 's/^name = "\(.*\)"$/\1/p' "$manifest" | head -n 1)"
  N="$name" V="$VERSION" perl -0pi -e 's/^name = "\Q$ENV{N}\E"\nversion = ".*"$/name = "$ENV{N}"\nversion = "$ENV{V}"/m' \
    rust/Cargo.lock
done
case "$VERSION" in *-*) TYPE=' type="development"' ;; *) TYPE='' ;; esac
# A pre-release on top is replaced (its successor supersedes it); a stable one stays in the history.
V="$VERSION" perl -0pi -e 's/^\s*<release version="[^"]*-[^"]*"[^>]*\/>\n//m if !/<release version="\Q$ENV{V}\E"/' \
  "$METAINFO"
if grep -q "<release version=\"$VERSION\"" "$METAINFO"; then
  echo "$METAINFO already lists $VERSION, left as it is"
else
  V="$VERSION" D="$DATE" T="$TYPE" perl -0pi -e \
    's/^(\s*)(<release )/$1<release version="$ENV{V}"$ENV{T} date="$ENV{D}" \/>\n$1$2/m' "$METAINFO"
fi

python3 -m unittest test_version
echo "Version $VERSION set. Review with: git diff"
