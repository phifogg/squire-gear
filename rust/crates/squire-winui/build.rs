//! The window's version = the workspace version plus SQUIRE_BUILD as semver build metadata, like
//! `squire --version`; on Windows also squire-settings.exe's version resource and icon (rust/build/windows_resource.rs).

include!("../../build/windows_resource.rs");

fn main() {
    println!("cargo:rerun-if-env-changed=SQUIRE_BUILD");
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let full = match std::env::var("SQUIRE_BUILD") {
        Ok(id) if !id.trim().is_empty() => format!("{version}+{}", id.trim()),
        _ => version,
    };
    println!("cargo:rustc-env=SQUIRE_VERSION={full}");
    windows_resource("Squire settings", "squire-settings.exe", &full);
}
