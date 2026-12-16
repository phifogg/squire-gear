//! `squire-gtk` (spike D of docs/rust-core.md): the Linux tray and settings window in Rust, one process.
//!
//! - `squire-gtk`: the top bar item (ksni); Settings… opens the window in the same process. A second
//!   `squire-gtk` (or `--settings`) only raises the window of the one running (GApplication's single instance).
//! - `squire-gtk --settings [--demo] [--plain] [--screenshot PATH [ZONE] [edit] [bytes]]`: the window alone.
//!
//! The Python tray needs GTK 3 (AppIndicator) and the window GTK 4, so they are two processes; ksni talks D-Bus
//! itself and needs no GTK, so here both share one.

mod core;
mod drawing;
mod mouse;
mod tray;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ksni::blocking::TrayMethods;

/// Own app id for the spike, so it runs next to the installed Python tray and window.
const APP_ID: &str = "io.github.phifogg.Squire.Gtk";
/// The tray's poll interval (the Python tray's POLL_SECONDS).
const POLL_SECONDS: u32 = 60;

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("squire-gtk {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    let mut options = window::Options {
        demo: args.iter().any(|a| a == "--demo"),
        plain: args.iter().any(|a| a == "--plain"),
        screenshot: Vec::new(),
    };
    if let Some(i) = args.iter().position(|a| a == "--screenshot") {
        options.screenshot = args[i + 1..]
            .iter()
            .take_while(|a| !a.starts_with("--"))
            .take(4)
            .cloned()
            .collect();
    }
    core::DEBUG.store(
        args.iter().any(|a| a == "--debug"),
        std::sync::atomic::Ordering::Relaxed,
    );
    let window_only = args.iter().any(|a| a == "--settings") || !options.screenshot.is_empty();

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(if options.screenshot.is_empty() {
            gio::ApplicationFlags::empty()
        } else {
            gio::ApplicationFlags::NON_UNIQUE // a screenshot run must not just raise an open window
        })
        .build();
    app.connect_startup(|_| {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(window::CSS);
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().expect("a display"),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });

    let open: Rc<RefCell<Option<Rc<window::Window>>>> = Rc::default();
    // the first activation of the tray process starts the tray only; every later one (Settings…, a second
    // squire-gtk) opens the window
    let tray_started = Rc::new(RefCell::new(false));
    {
        let (open, options, tray_started) = (open.clone(), options.clone(), tray_started.clone());
        app.connect_activate(move |app| {
            if !window_only && !*tray_started.borrow() {
                *tray_started.borrow_mut() = true;
                start_tray(app, open.clone(), options.clone());
                return;
            }
            show_window(app, &open, &options);
        });
    }
    // our own switches are not GTK's: GTK sees the program name only
    app.run_with_args(&[std::env::args().next().unwrap_or_default()])
}

/// Open the settings window, or raise the one open.
fn show_window(app: &adw::Application, open: &Rc<RefCell<Option<Rc<window::Window>>>>, options: &window::Options) {
    if let Some(w) = open.borrow().as_ref() {
        w.present();
        return;
    }
    let w = window::Window::new(app, options.clone());
    w.present();
    *open.borrow_mut() = Some(w);
    // forget it when it closes (the tray keeps running)
    let open = open.clone();
    if let Some(gtk_window) = app.active_window() {
        gtk_window.connect_close_request(move |_| {
            open.borrow_mut().take();
            glib::Propagation::Proceed
        });
    }
}

/// The top bar item: polls the batteries every minute (and notifies a low one once), and turns menu clicks into
/// window / refresh / quit on this thread.
fn start_tray(app: &adw::Application, open: Rc<RefCell<Option<Rc<window::Window>>>>, options: window::Options) {
    let hold = app.hold();
    let (sender, receiver) = async_channel::unbounded();
    let icon_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../linux/icons").to_owned();
    let tray = tray::Tray {
        models: core::models(),
        batteries: Vec::new(),
        icon_dir,
        commands: sender.clone(),
    };
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("squire-gtk: no top bar item ({e}); is a StatusNotifier host running?");
            return;
        }
    };
    let demo = options.demo;
    let poll = {
        let handle = handle.clone();
        move || {
            let handle = handle.clone();
            glib::spawn_future_local(async move {
                let batteries = gio::spawn_blocking(move || {
                    let batteries = core::read_batteries(demo);
                    if !demo {
                        squire_io::notify::notify_low_battery(&batteries);
                    }
                    batteries
                })
                .await
                .unwrap_or_default();
                handle.update(|t| t.batteries = batteries);
            });
        }
    };
    poll();
    {
        let poll = poll.clone();
        glib::timeout_add_seconds_local(POLL_SECONDS, move || {
            poll();
            glib::ControlFlow::Continue
        });
    }
    let app = app.clone();
    glib::spawn_future_local(async move {
        let _hold = hold; // the app runs while the tray does
        while let Ok(command) = receiver.recv().await {
            match command {
                tray::Command::Settings => show_window(&app, &open, &options),
                tray::Command::Refresh => poll(),
                tray::Command::Quit => {
                    handle.shutdown().wait();
                    app.quit();
                    break;
                }
            }
        }
    });
}
