"""Squire's library for the Linux tray and settings window, a shim over the Rust core (rust: the module squire_rust):
core (device models, reads, Apply), capabilities (each capability's choices and the edits it builds), kb_lighting,
settings and results (the dataclasses the core's JSON fills), presets, lighting_memory, notify, firmware (state and
wording), board (DMI), build (the build id) and state (state_dir). The command line tool is the Rust binary;
squire.py next to this folder only holds the version."""
