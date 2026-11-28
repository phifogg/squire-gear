"""Where Squire keeps its own files (notification state, remembered lighting, key presets, the device lock fallback)."""
import os
import sys
from pathlib import Path

IS_LINUX = sys.platform.startswith("linux")


def state_dir() -> Path:
    """Squire's own files. SQUIRE_STATE_DIR overrides it (the tests set it to a temp folder, so no test can touch a
    real notification state, remembered lighting or key presets)."""
    if os.environ.get("SQUIRE_STATE_DIR"):
        return Path(os.environ["SQUIRE_STATE_DIR"])
    if IS_LINUX:
        return Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local" / "state") / "squire-gear"
    return Path.home() / "Library" / "Application Support" / "squire-gear"
