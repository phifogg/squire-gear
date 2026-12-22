//! `squire-tray.exe`: Squire's Windows tray (docs/windows.md, step 3). A GUI program, so no console window opens
//! at login; the CLI is `squire.exe`. Built on every system so its portable parts are tested everywhere; it runs
//! on Windows only.
#![cfg_attr(windows, windows_subsystem = "windows")]
// off Windows only the tests use the portable parts
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod app;
mod icon;
mod settings;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    if let Err(e) = app::run() {
        // a GUI program has no console: say it in a box
        win::alert("Squire", &format!("Squire could not start: {e}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("squire-tray is the Windows tray; on Linux and macOS use squire");
    std::process::exit(1);
}
