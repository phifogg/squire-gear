//! The tray: one icon with a tooltip and a menu (each device's lines, Settings…, the switches, Debug, Refresh now, About,
//! Quit), on the main thread's Win32 message loop. A worker thread reads the batteries every minute and on Refresh
//! now (the device lock keeps it from interleaving with the CLI and the settings window), shows the low-battery toasts
//! and runs the daily firmware check if the window switched it on; results come back as a thread message.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use squire_core::battery::Battery;
use squire_core::registry::Registry;
use squire_core::session::Sessions;
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, GetSystemMetrics, PostQuitMessage, PostThreadMessageW, SetTimer, TranslateMessage,
    MSG, SM_CXSMICON, WM_APP, WM_QUIT, WM_TIMER,
};

use crate::icon;
use crate::settings::{settings_file, TraySettings};
use crate::win;

/// Seconds between two reads (the Linux tray's).
const POLL: Duration = Duration::from_secs(60);
/// How often the taskbar's light / dark setting is looked at (the icon follows it).
const THEME_CHECK_MS: u32 = 5000;
/// Thread messages: a menu click arrived, a read finished.
const WM_MENU: u32 = WM_APP + 1;
const WM_READ: u32 = WM_APP + 2;

/// What the worker thread does.
enum Job {
    Read { notify: bool },
    TestNotification,
    ResetNotifications,
}

/// What the worker hands back.
struct Done {
    batteries: Vec<Battery>,
    notification: String,
}

/// The tray's state, owned by the main thread.
struct State {
    models: Vec<(String, String, String)>,
    batteries: Vec<Battery>,
    pending: bool,
    refreshing: bool,
    settings: TraySettings,
    launch_at_login: bool,
    last_update: Option<String>,
    notification: String,
    light: bool,
}

/// Start the tray; returns when Quit is chosen. An already running tray makes this one leave at once.
pub fn run() -> Result<(), String> {
    if !win::first_instance() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    win::refresh_launch_at_login(&exe);
    let registry = Registry::bundled().map_err(|e| format!("devices.json: {e:?}"))?;
    let models = registry
        .devices()
        .iter()
        .map(|d| (d.id().to_owned(), d.name().to_owned(), d.kind().as_str().to_owned()))
        .collect();
    // SAFETY: plain Win32 call on this thread.
    let main_thread = unsafe { GetCurrentThreadId() };

    // `squire-tray --quit` ends the message loop like the menu's Quit
    // SAFETY: posting to a thread that runs a message loop.
    win::on_quit_request(move || unsafe {
        PostThreadMessageW(main_thread, WM_QUIT, 0, 0);
    });

    let (jobs, results) = worker(main_thread)?;
    let menu_events: Arc<std::sync::Mutex<Vec<MenuEvent>>> = Arc::default();
    {
        let menu_events = Arc::clone(&menu_events);
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            menu_events.lock().expect("menu events").push(event);
            // SAFETY: posting to a thread that runs a message loop.
            unsafe { PostThreadMessageW(main_thread, WM_MENU, 0, 0) };
        })));
    }

    let mut state = State {
        models,
        batteries: Vec::new(),
        pending: true,
        refreshing: true,
        settings: TraySettings::load(&settings_file()),
        launch_at_login: win::launch_at_login(),
        last_update: None,
        notification: if win::toast::register() {
            "ready"
        } else {
            "not registered"
        }
        .into(),
        light: win::light_taskbar(),
    };
    let tray = TrayIconBuilder::new()
        .with_tooltip(tooltip(&state))
        .with_icon(tray_icon_for(state.light)?)
        .with_menu(Box::new(menu(&state)))
        .build()
        .map_err(|e| format!("tray icon: {e}"))?;
    let _ = jobs.send(Job::Read {
        notify: state.settings.notify_when_low,
    });
    // SAFETY: a thread timer (no window): WM_TIMER arrives in this loop.
    unsafe { SetTimer(std::ptr::null_mut(), 0, THEME_CHECK_MS, None) };

    // SAFETY: the standard message loop; MSG is plain data.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        match msg.message {
            WM_MENU => {
                let events: Vec<MenuEvent> = std::mem::take(&mut *menu_events.lock().expect("menu events"));
                for event in events {
                    on_menu(event.id().0.as_str(), &mut state, &jobs, &exe);
                }
                update(&tray, &state);
            }
            WM_READ => {
                while let Ok(done) = results.try_recv() {
                    state.batteries = done.batteries;
                    state.notification = done.notification;
                    state.pending = false;
                    state.refreshing = false;
                    state.last_update = Some(win::local_time());
                }
                update(&tray, &state);
            }
            WM_TIMER => {
                let light = win::light_taskbar();
                if light != state.light {
                    state.light = light;
                    if let Ok(icon) = tray_icon_for(light) {
                        let _ = tray.set_icon(Some(icon));
                    }
                }
            }
            _ => {}
        }
        // SAFETY: the message just read.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    drop(tray);
    Ok(())
}

/// The worker thread: reads on a job or every `POLL`, shows toasts, posts `WM_READ` to the main thread.
fn worker(main_thread: u32) -> Result<(Sender<Job>, Receiver<Done>), String> {
    let (job_tx, job_rx) = mpsc::channel::<Job>();
    let (done_tx, done_rx) = mpsc::channel::<Done>();
    let poll_tx = job_tx.clone();
    std::thread::Builder::new()
        .name("squire-reads".into())
        .spawn(move || {
            // SAFETY: COM for this thread (the toasts are WinRT).
            unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
            let sessions = match Registry::bundled()
                .map_err(|e| format!("{e:?}"))
                .and_then(|r| Sessions::new(r).map_err(|e| e.to_string()))
            {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("squire-tray: {e}");
                    return;
                }
            };
            let mut notify_on_poll = true;
            loop {
                let job = match job_rx.recv_timeout(POLL) {
                    Ok(job) => job,
                    Err(RecvTimeoutError::Timeout) => Job::Read { notify: notify_on_poll },
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let mut notification = String::new();
                let batteries = match job {
                    Job::Read { notify } => {
                        notify_on_poll = notify;
                        let batteries = read_batteries(&sessions);
                        if notify {
                            for n in squire_io::notify::low_battery(&batteries) {
                                notification = status(win::toast::show(&n.title, &n.body, &n.device));
                            }
                        }
                        Some(batteries)
                    }
                    Job::TestNotification => {
                        notification = status(win::toast::show(
                            "Squire",
                            "Notifications work: a low battery shows up like this.",
                            "test",
                        ));
                        None
                    }
                    Job::ResetNotifications => {
                        let _ = squire_io::state::write_state_file(squire_io::state::NOTIFIED, "{}");
                        None
                    }
                };
                if let Some(batteries) = batteries {
                    let _ = done_tx.send(Done {
                        batteries,
                        notification,
                    });
                    // SAFETY: posting to the main thread's message loop.
                    unsafe { PostThreadMessageW(main_thread, WM_READ, 0, 0) };
                    daily_firmware_check(&sessions);
                } else if !notification.is_empty() {
                    eprintln!("squire-tray: notification: {notification}");
                }
            }
        })
        .map_err(|e| e.to_string())?;
    drop(poll_tx);
    Ok((job_tx, done_rx))
}

/// The daily firmware check, only when switched on in the settings window (firmware.json, looked at after every
/// read); a toast once per new version.
fn daily_firmware_check(sessions: &Sessions) {
    let now = squire_io::firmware::now();
    if !squire_io::firmware::daily_due(now) {
        return;
    }
    let checked = squire_io::system().and_then(|transport| {
        squire_io::firmware::run(sessions, transport.as_ref(), now, &squire_io::net::fetch_gearlink)
    });
    match checked {
        Ok((_, fresh)) => {
            for c in &fresh {
                let (title, body) = squire_core::firmware::notice(c);
                if let Err(e) = win::toast::show(&title, &body, &format!("firmware-{}", c.device)) {
                    eprintln!("squire-tray: notification: {e}");
                }
            }
        }
        Err(e) => eprintln!("squire-tray: firmware check: {e}"),
    }
}

fn status(shown: Result<(), String>) -> String {
    match shown {
        Ok(()) => "shown".into(),
        Err(e) => format!("failed: {e}"),
    }
}

/// HID first, Windows' Bluetooth level for a device without a HID value.
fn read_batteries(sessions: &Sessions) -> Vec<Battery> {
    let transport = match squire_io::system() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("squire-tray: {e}");
            return Vec::new();
        }
    };
    let registry = sessions.registry();
    let bluetooth = || {
        let connected = squire_io::windows_bt::connected(registry.vendor_id(), &|_: &str| {});
        squire_io::windows_bt::batteries(&connected, registry)
    };
    sessions
        .read_all(transport.as_ref(), Some(&bluetooth))
        .unwrap_or_else(|e| {
            eprintln!("squire-tray: battery read failed: {}", e.0);
            Vec::new()
        })
}

fn on_menu(id: &str, state: &mut State, jobs: &Sender<Job>, exe: &std::path::Path) {
    match id {
        "refresh" if !state.refreshing => {
            state.refreshing = true;
            let _ = jobs.send(Job::Read {
                notify: state.settings.notify_when_low,
            });
        }
        "settings" => {
            if let Err(text) = win::open_settings(exe) {
                win::message_box("Squire", &text);
            }
        }
        "notify" => {
            state.settings.notify_when_low = !state.settings.notify_when_low;
            state.settings.save(&settings_file());
        }
        "login" => {
            let wanted = !state.launch_at_login;
            win::set_launch_at_login(wanted, exe);
            state.launch_at_login = win::launch_at_login();
        }
        "test" => {
            let _ = jobs.send(Job::TestNotification);
        }
        "reset" => {
            let _ = jobs.send(Job::ResetNotifications);
        }
        "about" => win::message_box(
            "About Squire",
            &format!(
                "Squire {}\n\nBattery levels of ROG keyboards and mice.\n\nhttps://github.com/phifogg/squire-gear\n\
                 MIT licence. Protocol facts from G-Helper. Not affiliated with ASUS.",
                env!("SQUIRE_VERSION")
            ),
        ),
        // SAFETY: ends this thread's message loop.
        "quit" => unsafe { PostQuitMessage(0) },
        _ => {}
    }
}

fn tooltip(state: &State) -> String {
    let models: Vec<(&str, &str)> = state
        .models
        .iter()
        .map(|(id, _, kind)| (id.as_str(), kind.as_str()))
        .collect();
    squire_core::tray::tooltip(&models, &state.batteries, state.pending)
}

fn tray_icon_for(light: bool) -> Result<Icon, String> {
    // SAFETY: plain Win32 call: the small icon size at the system's scale (16 at 100 %).
    let size = u32::try_from(unsafe { GetSystemMetrics(SM_CXSMICON) })
        .unwrap_or(16)
        .max(16);
    Icon::from_rgba(icon::rgba(size, icon::colour(light)), size, size).map_err(|e| e.to_string())
}

fn menu(state: &State) -> Menu {
    let menu = Menu::new();
    let info = |text: &str| MenuItem::new(text, false, None);
    let mut items: Vec<Box<dyn IsMenuItem>> = Vec::new();
    let models: Vec<(&str, &str)> = state
        .models
        .iter()
        .map(|(id, _, kind)| (id.as_str(), kind.as_str()))
        .collect();
    let shown = squire_core::tray::shown(&models, &state.batteries);
    if shown.is_empty() {
        items.push(Box::new(info(squire_core::tray::nothing_found(state.pending))));
    }
    for (i, (id, name, _)) in shown.into_iter().map(|i| &state.models[i]).enumerate() {
        if i > 0 {
            items.push(Box::new(PredefinedMenuItem::separator()));
        }
        let battery = state.batteries.iter().find(|b| &b.device == id);
        for line in squire_core::tray::device_lines(name, battery, state.pending) {
            items.push(Box::new(info(&line)));
        }
    }
    items.push(Box::new(PredefinedMenuItem::separator()));
    items.push(Box::new(MenuItem::with_id("settings", "Settings…", true, None)));
    items.push(Box::new(PredefinedMenuItem::separator()));
    items.push(Box::new(CheckMenuItem::with_id(
        "notify",
        "Notify when low",
        true,
        state.settings.notify_when_low,
        None,
    )));
    items.push(Box::new(CheckMenuItem::with_id(
        "login",
        "Launch at login",
        true,
        state.launch_at_login,
        None,
    )));
    let debug = Submenu::new("Debug", true);
    let _ = debug.append(&info(&format!("Notifications: {}", state.notification)));
    let _ = debug.append(&info(&format!(
        "Last update: {}",
        state.last_update.as_deref().unwrap_or("–")
    )));
    let _ = debug.append(&MenuItem::with_id("test", "Send test notification", true, None));
    let _ = debug.append(&MenuItem::with_id("reset", "Reset notification state", true, None));
    items.push(Box::new(debug));
    items.push(Box::new(PredefinedMenuItem::separator()));
    let refresh = if state.refreshing {
        "Refreshing…"
    } else {
        "Refresh now"
    };
    items.push(Box::new(MenuItem::with_id("refresh", refresh, !state.refreshing, None)));
    items.push(Box::new(PredefinedMenuItem::separator()));
    items.push(Box::new(MenuItem::with_id("about", "About Squire", true, None)));
    items.push(Box::new(MenuItem::with_id("quit", "Quit", true, None)));
    for item in &items {
        let _ = menu.append(item.as_ref());
    }
    menu
}

fn update(tray: &TrayIcon, state: &State) {
    let _ = tray.set_tooltip(Some(tooltip(state)));
    tray.set_menu(Some(Box::new(menu(state))));
}
