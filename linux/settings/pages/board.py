"""The motherboard page: read-only, shown below the devices when Linux DMI names an ASUS board (squirelib.board).
Not a devices.json model: no battery, no capabilities, nothing to apply. The drawing and the texts live here; the
window builds the GTK page from them (window.build_board_page)."""
from squirelib import firmware
from squirelib.board import Board

from ..drawings.mouse import SHIELD

TITLE = "Not supported"   # the sidebar line under the board's name
BANNER = "This motherboard is shown for information only. Squire cannot configure it."
DESCRIPTION = ("Squire reads ASUS keyboards and mice over USB, not the motherboard: its lighting and sensors need "
               "SMBus and a kernel-level driver.")
OPENRGB = "https://openrgb.org"


def firmware_row(board: Board) -> tuple:
    """The board's row in the firmware page's table (squirelib.firmware.page_rows format): the installed BIOS;
    Squire knows no source for published BIOS versions."""
    return (board.model, board.bios_version or "–", "–", firmware.UNKNOWN, "Not checked by Squire")


def demo_board() -> Board:
    """A sample ASUS board for --demo / --screenshot (no DMI access)."""
    return Board(vendor="ASUSTeK COMPUTER INC.", model="ROG STRIX B550-I GAMING",
                 bios_version="3607", bios_date="03/18/2024")


def board_svg() -> str:
    """Neutral mini-ITX motherboard (own artwork, no ASUS marks): a PCB with a CPU socket and heatsink, two RAM slots,
    a PCIe slot and the chipset. Illustration only, no light zones."""
    holes = "".join(f'<circle cx="{x}" cy="{y}" r="5" fill="#0f1115" stroke="#3a404a"/>'
                    for x, y in ((28, 28), (292, 28), (28, 292), (292, 292)))
    ram = "".join(f'<rect x="{x}" y="60" width="10" height="150" rx="2" fill="#14171b" stroke="#3a404a"/>'
                  for x in (250, 268))
    fins = "".join(f'<rect x="{66 + i * 12}" y="70" width="6" height="86" fill="#232832"/>' for i in range(6))
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="320" height="320" viewBox="0 0 320 320">
<defs><linearGradient id="pcb" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#2a2f37"/><stop offset="1" stop-color="#1c2026"/></linearGradient></defs>
<rect x="12" y="12" width="296" height="296" rx="10" fill="url(#pcb)" stroke="#3a404a" stroke-width="1.5"/>
{holes}
<rect x="60" y="64" width="84" height="98" rx="4" fill="#191d23" stroke="#3a404a"/>{fins}
<rect x="56" y="200" width="150" height="16" rx="3" fill="#14171b" stroke="#3a404a"/>
<rect x="196" y="236" width="70" height="56" rx="4" fill="#191d23" stroke="#3a404a"/>
<path d="M206 246 L256 282 M256 246 L206 282" stroke="#3a404a" stroke-width="1.5"/>
{ram}
<rect x="18" y="60" width="26" height="150" rx="3" fill="#191d23" stroke="#3a404a"/>
<g transform="translate(96 232) scale(1.4)"><path d="{SHIELD}" fill="#14171b" fill-rule="evenodd" stroke="#3a404a" stroke-width="0.5"/></g>
</svg>"""
