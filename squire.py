"""Squire's product version, which every part shares (docs/rust-core.md, phase 8).

The command line tool is the Rust binary `squire` (rust/crates/squire-cli); this file only holds the version that
tools/bump-version.sh sets and test_version.py keeps equal to the Mac app, the Rust workspace and the metainfo.
The tray and the settings window import it from the folder squirelib/ sits in (the checkout, ~/.local/share or
/usr/share/squire-gear); squirelib/build.py adds the build id of a non-release build.
"""
__version__ = "0.9.0"
