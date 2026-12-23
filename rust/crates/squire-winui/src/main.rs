//! `squire-settings.exe`: Squire's settings window on Windows (docs/windows.md, step 5), a program of its own so the
//! tray stays small and does not share its fate. It writes only what the Apply button sends.
//!
//! `squire-settings [--demo] [--plain] [--debug] [--screenshot PATH [ZONE [edit [perkey|rainbow|raindrop]] [nobytes]]]`
//!
//! Built on every system so its portable parts are tested everywhere; it runs on Windows only.
#![cfg_attr(windows, windows_subsystem = "windows")]
// off Windows only the tests use the portable parts
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod controls;
mod editors;
mod options;
#[cfg(windows)]
mod picture;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    let options = match options::Options::parse(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(e) => {
            // a GUI program has no console: say it in a box
            win::alert("Squire", &e);
            std::process::exit(2);
        }
    };
    squire_ui::core::DEBUG.store(options.debug, std::sync::atomic::Ordering::Relaxed);
    // --demo and --screenshot run beside an open window
    if !options.demo && options.screenshot.is_none() && !win::first_instance() {
        win::raise(window::TITLE);
        return;
    }
    // without the Windows App Runtime the crate itself says what is missing and offers Microsoft's download page
    if let Err((code, text)) = window::run(options) {
        if !win::runtime_missing(code) {
            win::alert("Squire", &format!("The settings window could not start: {text}"));
        }
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("squire-settings is the Windows settings window; on Linux use squire --window, on macOS Squire.app");
    std::process::exit(1);
}
