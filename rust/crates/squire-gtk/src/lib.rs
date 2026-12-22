//! The Linux tray and settings window in one process, built into the `squire` CLI (squire-cli, feature `gui`),
//! which hands over to [`run`] when it sees one of [`is_gui`]'s flags:
//!
//! - `squire --app` (the app grid's entry): the tray and the window; in a running Squire it raises the window.
//! - `squire --tray` (the login autostart): the tray alone; nothing more if Squire already runs.
//! - `squire --window [--demo] [--plain] [--screenshot PATH [ZONE] [edit] [nobytes]]`: the window alone
//!   (`--screenshot` runs beside a running Squire).
//! - `--debug`: the core's log lines on stderr.
//!
//! One GApplication (app id `io.github.phifogg.Squire`) keeps it one instance: a second start hands its command
//! line to the first. ksni speaks D-Bus itself, so the tray needs no GTK 3 and shares the process with the window.

mod editors;
mod notifier;
mod pages;
mod tray;
mod widgets;
mod window;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ksni::blocking::TrayMethods;
use squire_core::firmware;
use squire_ui::{core, drawings};

/// The app id: desktop entry, metainfo and single instance.
const APP_ID: &str = "io.github.phifogg.Squire";
/// The product version with the build id (build.rs).
const VERSION: &str = env!("SQUIRE_VERSION");
/// The tray's poll interval.
const POLL_SECONDS: u32 = 60;

/// The process: the window (if open), the tray (if started) and the options the first start gave.
struct App {
    options: window::Options,
    window: RefCell<Option<Rc<window::Window>>>,
    tray: RefCell<Option<ksni::blocking::Handle<tray::Tray>>>,
    notifier: notifier::Notifier,
    about: RefCell<Option<adw::AboutWindow>>,
    checking_firmware: Cell<bool>,
}

/// The flags that start the tray or the window instead of the command line tool.
pub const GUI_FLAGS: [&str; 3] = ["--app", "--tray", "--window"];

/// Whether `args` (without the program name) ask for the tray or the window.
pub fn is_gui(args: &[String]) -> bool {
    args.iter().any(|a| GUI_FLAGS.contains(&a.as_str()))
}

/// Run the tray and / or the window as `args` (without the program name) say, until they quit.
pub fn run(args: Vec<String>) -> std::process::ExitCode {
    unsnap_environment();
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

    let mut flags = gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    if !options.screenshot.is_empty() {
        flags |= gio::ApplicationFlags::NON_UNIQUE; // a screenshot run must not just raise an open window
    }
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name("squire-gear");
        let provider = gtk::CssProvider::new();
        provider.load_from_string(window::CSS);
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().expect("a display"),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    });
    let state = Rc::new(App {
        options,
        window: RefCell::default(),
        tray: RefCell::default(),
        notifier: notifier::Notifier::new(),
        about: RefCell::default(),
        checking_firmware: Cell::new(false),
    });
    // runs in the first instance, with the command line of whichever start it was
    app.connect_command_line(move |app, command_line| {
        let args: Vec<String> = command_line
            .arguments()
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let has = |flag: &str| args.iter().any(|a| a == flag);
        if has("--app") || has("--tray") {
            start_tray(app, &state);
        }
        if has("--app") || has("--window") || has("--screenshot") {
            show_window(app, &state);
        }
        glib::ExitCode::SUCCESS
    });
    let argv: Vec<String> = std::iter::once("squire".to_owned()).chain(args).collect();
    if app.run_with_args(&argv) == glib::ExitCode::SUCCESS {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

/// Started from a snap (the VS Code terminal), GTK would load the snap's GSettings schemas and modules and may
/// abort. Restore the session's own values before GTK starts (the Python apps' unsnap_environment).
fn unsnap_environment() {
    const SUFFIX: &str = "_VSCODE_SNAP_ORIG";
    for (key, original) in std::env::vars_os() {
        let key = key.to_string_lossy().into_owned();
        if let Some(name) = key.strip_suffix(SUFFIX) {
            // SAFETY: single-threaded, before GTK or any other thread starts
            unsafe {
                std::env::remove_var(&key);
                if original.is_empty() {
                    std::env::remove_var(name);
                } else {
                    std::env::set_var(name, &original);
                }
            }
        }
    }
    for name in [
        "GSETTINGS_SCHEMA_DIR",
        "GTK_PATH",
        "GTK_EXE_PREFIX",
        "GTK_IM_MODULE_FILE",
        "GIO_MODULE_DIR",
        "LOCPATH",
    ] {
        if std::env::var(name).is_ok_and(|v| v.contains("/snap/")) {
            // SAFETY: as above
            unsafe { std::env::remove_var(name) };
        }
    }
}

/// Open the settings window, or raise the one open.
fn show_window(app: &adw::Application, state: &Rc<App>) {
    if let Some(w) = state.window.borrow().as_ref() {
        w.present();
        return;
    }
    let w = window::Window::new(app, state.options.clone());
    // the window's firmware check notifies through the process's notifier (one notification per key)
    let weak = Rc::downgrade(state);
    *w.notify.borrow_mut() = Some(Box::new(move |title, body, key| {
        if let Some(state) = weak.upgrade() {
            state.notifier.post(title, body, key);
        }
    }));
    let weak = Rc::downgrade(state);
    w.gtk_window().connect_close_request(move |_| {
        if let Some(state) = weak.upgrade() {
            state.window.borrow_mut().take(); // the tray keeps running
        }
        glib::Propagation::Proceed
    });
    w.present();
    *state.window.borrow_mut() = Some(w);
}

/// The About window, one at a time.
fn show_about(app: &adw::Application, state: &Rc<App>) {
    if let Some(about) = state.about.borrow().as_ref() {
        about.present();
        return;
    }
    let about = adw::AboutWindow::builder()
        .application(app)
        .application_name("Squire")
        .application_icon("squire-gear")
        .version(VERSION)
        .comments("Battery and settings for ASUS ROG keyboards and mice.")
        .website("https://github.com/phifogg/squire-gear")
        .issue_url("https://github.com/phifogg/squire-gear/issues")
        .developer_name("Daniel Draes")
        .copyright("© Daniel Draes")
        .license_type(gtk::License::MitX11)
        .build();
    about.add_legal_section(
        "Sources",
        None,
        gtk::License::Custom,
        Some(
            "Protocol facts from G-Helper, OpenRGB, libratbag and captures of Armoury Crate; no code copied.\n\
             Not affiliated with or endorsed by ASUS. ASUS and ROG are trademarks of ASUSTeK Computer Inc.",
        ),
    );
    let weak = Rc::downgrade(state);
    about.connect_close_request(move |_| {
        if let Some(state) = weak.upgrade() {
            state.about.borrow_mut().take();
        }
        glib::Propagation::Proceed
    });
    about.present();
    *state.about.borrow_mut() = Some(about);
}

/// The top bar item, once per process: polls the batteries every minute, notifies a low one once (if on), runs the
/// daily firmware check (if on) and turns menu clicks into actions on this thread.
fn start_tray(app: &adw::Application, state: &Rc<App>) {
    if state.tray.borrow().is_some() {
        return;
    }
    let (sender, receiver) = async_channel::unbounded();
    // an entry from 0.9 (/usr/bin/squire-tray) or for a moved binary now starts this one
    if let Ok(exe) = std::env::current_exe() {
        if !state.options.demo && tray::refresh_launch_at_login(&tray::autostart_file(), &exe) {
            eprintln!("squire: launch at login now runs {} --tray", exe.display());
        }
    }
    let tray = tray::Tray {
        models: core::models(),
        batteries: Vec::new(),
        first_poll_pending: true,
        refreshing: false,
        settings: tray::TraySettings::load(&tray::settings_file()),
        launch_at_login: tray::autostart_file().exists(),
        notification_status: state.notifier.status(),
        last_update: None,
        icon_dir: icon_dir(),
        commands: sender,
    };
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("squire: no top bar item ({e}); is a StatusNotifier host running?");
            return;
        }
    };
    *state.tray.borrow_mut() = Some(handle);
    let hold = app.hold(); // the app runs while the tray does, window or not
    poll(state);
    maybe_check_firmware(state);
    {
        let weak = Rc::downgrade(state);
        glib::timeout_add_seconds_local(POLL_SECONDS, move || {
            let Some(state) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            poll(&state);
            maybe_check_firmware(&state);
            glib::ControlFlow::Continue
        });
    }
    let (app, state) = (app.clone(), Rc::clone(state));
    glib::spawn_future_local(async move {
        let _hold = hold;
        while let Ok(command) = receiver.recv().await {
            if !run_command(&app, &state, command) {
                break;
            }
        }
    });
}

/// One menu click; false = quit.
fn run_command(app: &adw::Application, state: &Rc<App>, command: tray::Command) -> bool {
    use tray::Command;
    let tray = state.tray.borrow().clone();
    let update = |f: &dyn Fn(&mut tray::Tray)| {
        if let Some(h) = &tray {
            h.update(f);
        }
    };
    match command {
        Command::Settings => show_window(app, state),
        Command::Refresh => poll(state),
        Command::About => show_about(app, state),
        Command::Notify(on) => update(&|t| {
            t.settings.notify_when_low = on;
            t.settings.save(&tray::settings_file());
        }),
        Command::Percentages(on) => update(&|t| {
            t.settings.show_percentages = on;
            t.settings.save(&tray::settings_file());
        }),
        Command::LaunchAtLogin(on) => {
            let exe = std::env::current_exe().unwrap_or_else(|_| "squire".into());
            let exists = tray::set_launch_at_login(on, &tray::autostart_file(), &exe);
            update(&|t| t.launch_at_login = exists);
        }
        Command::TestNotification => state.notifier.post(
            "Squire test: battery low",
            "This is a test notification. No real battery is low.",
            "test",
        ),
        Command::ResetNotifications => {
            let _ = std::fs::remove_file(squire_io::state::state_dir().join(squire_io::state::NOTIFIED));
        }
        Command::Quit => {
            if let Some(h) = state.tray.borrow_mut().take() {
                h.shutdown().wait();
            }
            app.quit();
            return false;
        }
    }
    true
}

/// Read the batteries off the GTK thread; then the low-battery notices (if on) and the tray's new state.
fn poll(state: &Rc<App>) {
    let Some(handle) = state.tray.borrow().clone() else {
        return;
    };
    let busy = handle
        .update(|t| std::mem::replace(&mut t.refreshing, true))
        .unwrap_or(true);
    if busy {
        return;
    }
    let demo = state.options.demo;
    let state = Rc::clone(state);
    glib::spawn_future_local(async move {
        let notify = handle.update(|t| t.settings.notify_when_low).unwrap_or(false) && !demo;
        let (batteries, notices) = gio::spawn_blocking(move || {
            let batteries = core::read_batteries(demo);
            let notices = if notify {
                squire_io::notify::low_battery(&batteries)
            } else {
                Vec::new()
            };
            (batteries, notices)
        })
        .await
        .unwrap_or_default();
        for n in notices {
            state.notifier.post(&n.title, &n.body, &n.device);
        }
        let status = state.notifier.status();
        let time = glib::DateTime::now_local()
            .and_then(|d| d.format("%H:%M:%S"))
            .map(|s| s.to_string())
            .ok();
        handle.update(move |t| {
            t.batteries = batteries;
            t.first_poll_pending = false;
            t.refreshing = false;
            t.notification_status = status;
            t.last_update = time;
        });
    });
}

/// The daily firmware check, only when switched on in the window (firmware.json, read every tick); notifies each
/// update once.
fn maybe_check_firmware(state: &Rc<App>) {
    if state.options.demo || state.checking_firmware.get() {
        return;
    }
    let saved = squire_io::firmware::load_state();
    let time = |key: &str| saved.get(key).and_then(serde_json::Value::as_f64);
    if !firmware::daily(&saved) || !firmware::is_due(time("checked"), time("attempted"), squire_io::firmware::now()) {
        return;
    }
    state.checking_firmware.set(true);
    let state = Rc::clone(state);
    glib::spawn_future_local(async move {
        let result = gio::spawn_blocking(|| {
            let transport = squire_io::system()?;
            squire_io::firmware::run(
                core::sessions(),
                transport.as_ref(),
                squire_io::firmware::now(),
                &squire_io::net::fetch_gearlink,
            )
        })
        .await
        .unwrap_or_else(|_| Err("the check stopped".into()));
        state.checking_firmware.set(false);
        match result {
            Ok((_, fresh)) => {
                for c in &fresh {
                    let (title, body) = firmware::notice(c);
                    state.notifier.post(&title, &body, &format!("firmware-{}", c.device));
                }
            }
            Err(e) => eprintln!("squire: firmware check: {e}"),
        }
    });
}

/// The folder with the top bar icons: /usr/share/squire-gear/icons for the packages, the user's data folder
/// (~/.local/share/squire-gear/icons) for linux/install.sh, else linux/icons in the checkout it was built from.
fn icon_dir() -> String {
    let packaged = std::path::Path::new("/usr/share/squire-gear/icons");
    if std::env::current_exe().is_ok_and(|e| e.starts_with("/usr")) && packaged.exists() {
        return packaged.to_string_lossy().into_owned();
    }
    let user = glib::user_data_dir().join("squire-gear").join("icons");
    if user.join("squire-gear-symbolic.svg").exists() {
        return user.to_string_lossy().into_owned();
    }
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../../linux/icons").to_owned()
}
