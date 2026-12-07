"""The ASUS motherboard, read from Linux DMI / SMBIOS (/sys/class/dmi/id): identity and BIOS version only.

Read-only, stdlib, no root, no driver, no HID. Squire cannot configure a board: its lighting and sensors need SMBus
and a kernel-level driver (OpenRGB's domain), outside Squire's HID model. Not on macOS (no ASUS boards there)."""
from dataclasses import dataclass
from pathlib import Path
from typing import Optional

from . import state

DMI_DIR = Path("/sys/class/dmi/id")   # readable without root


@dataclass
class Board:
    vendor: str              # DMI board_vendor, e.g. "ASUSTeK COMPUTER INC."
    model: str               # DMI board_name, e.g. "ROG STRIX B550-I GAMING"
    bios_version: str = ""   # DMI bios_version, e.g. "3607"
    bios_date: str = ""      # DMI bios_date, e.g. "03/18/2024"

    def bios(self) -> str:
        """The BIOS version with its date, as --list and the settings window show it."""
        text = self.bios_version or "unknown"
        return f"{text} ({self.bios_date})" if self.bios_date else text


def read_board(dmi_dir: Path = DMI_DIR) -> Optional[Board]:
    """The ASUS motherboard, or None off Linux, without DMI, or for a board from another vendor."""
    if not state.IS_LINUX:
        return None

    def read(name: str) -> str:
        try:
            return (dmi_dir / name).read_text(errors="replace").strip()
        except OSError:
            return ""

    vendor, model = read("board_vendor"), read("board_name")
    if not model or not vendor.upper().startswith("ASUSTEK"):
        return None
    return Board(vendor=vendor, model=model, bios_version=read("bios_version"), bios_date=read("bios_date"))
