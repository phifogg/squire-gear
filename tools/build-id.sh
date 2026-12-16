#!/bin/sh
# Prints the build id every build that is not a release carries as semver build metadata (0.7.0+<id>), so the
# version a package, the CLI, the tray or the window shows always says which build is running:
#   <branch>.<YYYYMMDD, UTC>.<commit, 7>[.dirty]     e.g. main.20261216.d377f95
# Prints nothing for a release: a clean checkout at the tag v<__version__>. Outside a git checkout: "nogit".
# Used by linux/build-packages.sh (unless BUILD_SUFFIX is given: pr<N>.<date>.<sha7> in CI), both installers
# (BUILD next to squire.py) and squirelib/build.py when Squire runs from a checkout.
set -eu
cd "$(dirname "$0")/.."
version="$(sed -n 's/^__version__ = "\(.*\)"/\1/p' squire.py)"
if ! git rev-parse --git-dir >/dev/null 2>&1; then
  echo nogit
  exit 0
fi
dirty=""
git diff --quiet HEAD -- 2>/dev/null || dirty=".dirty"
if [ -z "$dirty" ] && git tag --points-at HEAD | grep -qx "v$version"; then
  exit 0
fi
# semver build metadata allows [0-9A-Za-z-] only: feature/x -> feature-x
branch="$(git rev-parse --abbrev-ref HEAD | tr -c 'A-Za-z0-9-\n' '-')"
echo "$branch.$(date -u +%Y%m%d).$(git rev-parse --short=7 HEAD)$dirty"
