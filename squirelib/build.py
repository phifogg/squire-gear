"""Which build of Squire is running: __version__ plus the build id (semver build metadata) of every build that is
not a release, e.g. 0.7.0+main.20261216.d377f95. Packages and both installers write it to BUILD next to squire.py
(empty for a release); from a git checkout tools/build-id.sh computes it. Shown by --version and the About dialog."""
import subprocess
from functools import lru_cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent   # squire.py's folder: the checkout, or /usr/share/squire-gear


@lru_cache(maxsize=1)
def build_id() -> str:
    """The BUILD file's id, else tools/build-id.sh's (a checkout), else none."""
    file = ROOT / "BUILD"
    if file.is_file():
        return file.read_text().strip()
    script = ROOT / "tools" / "build-id.sh"
    if script.is_file():
        try:
            return subprocess.run(["sh", str(script)], capture_output=True, text=True, timeout=5).stdout.strip()
        except (OSError, subprocess.SubprocessError):
            pass
    return ""


def full_version() -> str:
    """0.7.0 for a release, 0.7.0+<build id> for anything else."""
    from squire import __version__   # squire.py imports squirelib: only here, not at import time
    return f"{__version__}+{build_id()}" if build_id() else __version__
