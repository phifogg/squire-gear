// Shared by the build.rs of squire-cli and squire-win (`include!`): the Windows version resource and icon of an
// exe (Explorer's icon and Properties > Details: "Squire", the description, the version with its build id). Does
// nothing unless the target is Windows. The icon file is assembled here from the Mac app's PNGs (an .ico may hold
// PNG images), so there is one set of icon artwork.

/// The Mac app icon's PNGs, by size: the .ico's images.
#[allow(dead_code)] // used on Windows hosts only
const ICON_PNGS: [(u32, &str); 4] = [(16, "icon_16.png"), (32, "icon_32.png"), (64, "icon_64.png"), (256, "icon_256.png")];

/// An .ico with each PNG as one image (Windows Vista and later read PNG images in an .ico).
#[allow(dead_code)] // used on Windows hosts only
fn ico_from_pngs(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = images.len() as u16;
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]); // reserved, type 1 = icon
    ico.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, png) in images {
        // width and height 0 mean 256
        let side = if *size >= 256 { 0 } else { *size as u8 };
        ico.extend_from_slice(&[side, side, 0, 0]); // width, height, no palette, reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        ico.extend_from_slice(png);
    }
    ico
}

/// Embed the version resource and the icon when building for Windows. `full_version` = the version with the build
/// id (SQUIRE_VERSION), shown as the product version.
#[allow(unused_variables)]
fn windows_resource(description: &str, original_filename: &str, full_version: &str) {
    // winresource is a build dependency on Windows hosts only (cfg(windows) means the host there)
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
            return;
        }
        let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"));
        let icons = manifest.join("../../../macos/App/Assets.xcassets/AppIcon.appiconset");
        let images: Vec<(u32, Vec<u8>)> = ICON_PNGS
            .iter()
            .map(|(size, name)| {
                let path = icons.join(name);
                println!("cargo:rerun-if-changed={}", path.display());
                (*size, std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
            })
            .collect();
        let ico = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets it")).join("squire.ico");
        std::fs::write(&ico, ico_from_pngs(&images)).expect("write the .ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico.to_str().expect("a UTF-8 path"))
            .set("ProductName", "Squire")
            .set("FileDescription", description)
            .set("ProductVersion", full_version)
            .set("OriginalFilename", original_filename)
            .set("LegalCopyright", "MIT licence, github.com/phifogg/squire-gear");
        res.compile().expect("the Windows resource compiler (rc.exe from the Windows SDK)");
    }
}
