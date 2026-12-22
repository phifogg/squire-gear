//! The motherboard page: read-only, listed below the devices when Linux DMI names an ASUS board
//! (squire_io::board). Not a devices.json model: no battery, no capabilities, nothing to apply. The texts and the
//! drawing live here; the window builds the page from them (window/info.rs).

use squire_io::board::Board;

use super::firmware::Row;
use crate::drawings::mouse::SHIELD;
use squire_core::firmware::Status;

/// The sidebar line under the board's name.
pub const TITLE: &str = "Not supported";
/// The banner above the page.
pub const BANNER: &str = "This motherboard is shown for information only. Squire cannot configure it.";
/// Below the board's name.
pub const DESCRIPTION: &str = "Squire reads ASUS keyboards and mice over USB, not the motherboard: its lighting and \
                               sensors need SMBus and a kernel-level driver.";
/// Where the board's lighting and sensors are handled.
pub const OPENRGB: &str = "https://openrgb.org";

/// The board's row in the firmware page's table: the installed BIOS; Squire knows no source for published BIOS
/// versions.
pub fn firmware_row(board: &Board) -> Row {
    Row {
        name: board.model.clone(),
        installed: if board.bios_version.is_empty() {
            "–".into()
        } else {
            board.bios_version.clone()
        },
        published: "–".into(),
        status: Status::Unknown,
        text: "Not checked by Squire".into(),
    }
}

/// A sample ASUS board for `--demo` / `--screenshot` (no DMI access).
pub fn demo_board() -> Board {
    Board {
        vendor: "ASUSTeK COMPUTER INC.".into(),
        model: "ROG STRIX B550-I GAMING".into(),
        bios_version: "3607".into(),
        bios_date: "03/18/2024".into(),
    }
}

/// A neutral mini-ITX motherboard (own artwork, no ASUS marks): a PCB with a CPU socket and heatsink, two RAM
/// slots, a PCIe slot and the chipset. Illustration only, no light zones.
pub fn board_svg() -> String {
    let holes: String = [(28, 28), (292, 28), (28, 292), (292, 292)]
        .iter()
        .map(|(x, y)| format!(r##"<circle cx="{x}" cy="{y}" r="5" fill="#0f1115" stroke="#3a404a"/>"##))
        .collect();
    let ram: String = [250, 268]
        .iter()
        .map(|x| format!(r##"<rect x="{x}" y="60" width="10" height="150" rx="2" fill="#14171b" stroke="#3a404a"/>"##))
        .collect();
    let fins: String = (0..6)
        .map(|i| {
            format!(
                r##"<rect x="{}" y="70" width="6" height="86" fill="#232832"/>"##,
                66 + i * 12
            )
        })
        .collect();
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="320" viewBox="0 0 320 320">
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
</svg>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_row_shows_the_bios_only() {
        let row = firmware_row(&demo_board());
        assert_eq!(
            (row.name.as_str(), row.installed.as_str()),
            ("ROG STRIX B550-I GAMING", "3607")
        );
        assert_eq!((row.published.as_str(), row.status), ("–", Status::Unknown));
        let mut board = demo_board();
        board.bios_version.clear();
        assert_eq!(firmware_row(&board).installed, "–");
    }

    #[test]
    fn drawing_is_one_svg() {
        let svg = board_svg();
        assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
        assert_eq!(svg.matches("<circle").count(), 4);
    }
}
