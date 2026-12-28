//! The window (WinUI 3 through windows-reactor), laid out like the Linux and Mac ones: devices on the left, the
//! selected device drawn in the middle with clickable zones, the zone's editor on the right with the apply bar below
//! it. One component holds the state and describes the whole window after every message; reads and Apply run on a
//! worker thread. Only Apply writes, on its button and never in the demo.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use squire_core::battery::Battery;
use squire_core::firmware::{Status, HOW_TO_UPDATE};
use squire_core::session::WriteResult;
use squire_core::settings::{KeyboardSettings, MouseSettings, Settings};
use squire_ui::core::{self, status_of, Model, Reading};
use squire_ui::drawings::{self, keyboard as kb_drawing, mouse as mouse_drawing};
use squire_ui::pages::keyboard::KeyboardPage;
use squire_ui::pages::mouse::MousePage;
use squire_ui::pages::{self, apply, firmware, keyboard_logic, mouse_logic, Page, Work};
use windows_reactor::*;

use crate::controls::{self, Rows};
use crate::editors::{self, Change, Row};
use crate::options::Options;
use crate::picture;
use crate::win;

/// The sidebar's entry below the devices (not a model id).
const FIRMWARE: &str = "squire.firmware";
/// The window's title; a second start finds the open window by it.
pub const TITLE: &str = "Squire Settings";
/// The right column's width.
const INSPECTOR_W: f64 = 380.0;
/// A card's height (title and one line).
const CARD_H: f64 = 54.0;
/// The drawings' pixels per unit: sharp up to 200 % display scaling.
const DRAWING_SCALE: f32 = 2.0;
/// Segoe Fluent Icons / Segoe MDL2 Assets, both part of Windows.
const ICON_KEYBOARD: &str = "\u{E92E}";
const ICON_MOUSE: &str = "\u{E962}";
const ICON_GAMEPAD: &str = "\u{E7FC}";
const ICON_REFRESH: &str = "\u{E72C}";
const ICON_FIRMWARE: &str = "\u{E896}"; // Download

/// Held while Apply writes: closing the window must not end the program between a write and its save.
static WRITING: Mutex<()> = Mutex::new(());

/// Open the window; returns when it is closed and nothing is being written any more. An error is Windows' code and its
/// text.
pub fn run(options: Options) -> Result<(), (i32, String)> {
    let result = App::run_component::<SettingsWindow>(options).map_err(|e| (e.code().0, e.to_string()));
    drop(WRITING.lock());
    result
}

/// What happened.
#[derive(Clone)]
pub enum Message {
    /// Read the devices again.
    Refresh,
    /// A read finished.
    Loaded(Box<Reading>),
    /// A device chosen in the sidebar.
    Device(String),
    /// A zone or card of the page shown.
    Zone(String),
    /// A change made in an editor of the device: pending, not sent.
    Edit(String, Change),
    /// A click or drag on the keyboard drawing while per-key colours are edited (drawing coordinates).
    Paint(f64, f64),
    /// A control reported something that changes nothing.
    Nothing,
    /// Drop the pending edits of the page shown.
    Revert,
    /// Write the pending edits of the page shown.
    Apply,
    /// Apply finished: the device, what was to be written, what came of it.
    Applied(String, Vec<Work>, Vec<WriteResult>),
    /// The message above the page has been there long enough (or was closed).
    ToastOver,
    /// Alt was pressed: offer "Show bytes".
    Alt,
    /// "Show bytes" switched.
    ShowBytes(bool),
    /// "Save as…" of the key presets.
    AskPresetName,
    /// The name typed there.
    PresetName(String),
    /// "Delete" of the key presets.
    AskDeletePreset,
    /// "Check daily" of the firmware page switched.
    Daily(bool),
    /// Check for new firmware now.
    CheckFirmware,
    /// That check ended; `Some`: why it failed.
    FirmwareChecked(Option<String>),
    /// The dialog was answered.
    Answered(ContentDialogResult),
    /// "Report…" on an untested model's banner.
    Report,
    /// Ask for the native window (again, until it is there).
    Opening,
    /// The native window exists.
    Opened(isize),
    /// `--screenshot`: take it now.
    Capture,
}

/// The dialog open over the window.
#[derive(Clone)]
enum Dialog {
    /// Changes that did not go through, one line each.
    NotApplied(String),
    /// The name for a key preset.
    SavePreset(String),
    /// Delete this key preset?
    DeletePreset(String),
    /// Send untested writes to this model (id)?
    Untested(String),
    /// The device report: its text and the link to the prefilled issue.
    Report(String, String),
}

/// The state behind the window.
pub struct SettingsWindow {
    options: Options,
    models: Vec<Model>,
    /// One page per model id.
    pages: HashMap<String, Page>,
    reading: Reading,
    loading: bool,
    /// Model id of the page shown; `None`: no device found (or not read yet).
    device: Option<String>,
    window: isize,
    /// Waits for the native window.
    opening: Option<ComponentTimer>,
    /// `--screenshot`'s delay.
    capturing: Option<ComponentTimer>,
    /// Apply is running: no edit, no read until it is done.
    applying: bool,
    /// "Show bytes" is offered (Alt was pressed, until the window closes).
    bytes_unlocked: bool,
    show_bytes: bool,
    /// The short message above the page: good news or not.
    toast: Option<(bool, String)>,
    toasting: Option<ComponentTimer>,
    dialog: Option<Dialog>,
    /// firmware.json as last read (its page).
    firmware: serde_json::Map<String, serde_json::Value>,
    checking_firmware: bool,
    firmware_error: Option<String>,
    /// The last drawing: its SVG and the picture, so an unchanged one is not drawn again.
    drawing: RefCell<Option<(String, EncodedImage)>>,
}

impl SettingsWindow {
    fn refresh(&mut self, cx: &ComponentContext<Self>) {
        if self.loading || self.applying {
            return;
        }
        self.loading = true;
        let demo = self.options.demo;
        cx.spawn_background(move |_| Message::Loaded(Box::new(core::read(demo))));
    }

    fn loaded(&mut self, reading: Reading) {
        self.loading = false;
        self.reading = reading;
        for (id, page) in &mut self.pages {
            if let Some(s) = self.reading.settings.get(id) {
                page.loaded(s, self.options.demo);
            }
        }
        let listed = self.reading.listed(&self.models);
        if self.device.as_deref() != Some(FIRMWARE) && !listed.iter().any(|m| Some(&m.id) == self.device.as_ref()) {
            self.device = listed.first().map(|m| m.id.clone());
        }
    }

    fn select_zone(&mut self, zone: &str) {
        match self.device.as_ref().and_then(|d| self.pages.get_mut(d)) {
            Some(Page::Mouse(p)) => p.selected = zone.into(),
            Some(Page::Keyboard(p)) => p.selected = zone.into(),
            None => {}
        }
    }

    /// The page shown with its settings, when they were read.
    fn shown(&mut self) -> Option<(&str, &mut Page, &mut Settings)> {
        let id = self.device.as_deref()?;
        Some((id, self.pages.get_mut(id)?, self.reading.settings.get_mut(id)?))
    }

    fn edit(&mut self, device: &str, change: Change) {
        if self.applying {
            return; // what is being written must stay what the page says
        }
        if let (Some(page), Some(s)) = (self.pages.get_mut(device), self.reading.settings.get(device)) {
            editors::change(page, s, change);
        }
    }

    fn paint(&mut self, x: f64, y: f64) {
        let Some((id, Page::Keyboard(page), Settings::Keyboard(k))) = self.shown() else {
            return;
        };
        if let Some(key) = kb_drawing::key_at(&page.caps, k, x, y) {
            let id = id.to_owned();
            self.edit(&id, Change::PaintKey(key));
        }
    }

    fn apply(&mut self, cx: &ComponentContext<Self>) {
        if self.applying || self.loading {
            return;
        }
        let Some((device, page, s)) = self.shown() else { return };
        let (device, work) = (device.to_owned(), apply::ordered(page.work(s)));
        if work.is_empty() {
            return;
        }
        if apply::needs_acceptance(&device, &work, self.options.demo) {
            // asked first; "Write anyway" accepts the model and applies again
            self.dialog = Some(Dialog::Untested(device));
            return;
        }
        self.applying = true;
        let demo = self.options.demo;
        cx.spawn_background(move |_| {
            let _writing = WRITING.lock();
            let results = apply::write_all(&device, &work, demo);
            Message::Applied(device, work, results)
        });
    }

    fn applied(&mut self, cx: &ComponentContext<Self>, device: &str, work: &[Work], results: &[WriteResult]) {
        self.applying = false;
        let (Some(page), Some(s)) = (self.pages.get_mut(device), self.reading.settings.get_mut(device)) else {
            return;
        };
        match apply::finish(page, s, work, results) {
            Ok(done) if self.options.demo => self.toast(cx, true, format!("{done} (demo, nothing sent)")),
            Ok(done) => self.toast(cx, true, done),
            Err(lines) => self.dialog = Some(Dialog::NotApplied(lines.join("\n"))),
        }
    }

    fn toast(&mut self, cx: &ComponentContext<Self>, good: bool, text: String) {
        self.toast = Some((good, text));
        self.toasting = Some(cx.set_timeout(Duration::from_secs(5), Message::ToastOver));
    }

    /// The name offered for a new key preset: the chosen one, if it is the user's own.
    fn ask_preset_name(&mut self) {
        let Some((id, Page::Keyboard(page), Settings::Keyboard(k))) = self.shown() else {
            return;
        };
        let (_, builtin) = core::key_presets(id, k.iso);
        let name = page.preset.clone().filter(|p| !builtin.contains(p)).unwrap_or_default();
        self.dialog = Some(Dialog::SavePreset(name));
    }

    fn answered(&mut self, cx: &ComponentContext<Self>, answer: ContentDialogResult) {
        let dialog = self.dialog.take();
        if answer != ContentDialogResult::Primary {
            return;
        }
        if let Some(Dialog::Report(_, url)) = &dialog {
            if let Err(e) = win::open_url(url) {
                eprintln!("squire-settings: could not open the browser: {e}");
            }
            return;
        }
        if let Some(Dialog::Untested(device)) = &dialog {
            if let Err(e) = core::accept_untested(device) {
                // accepted for this run all the same; only the next run will ask again
                eprintln!("squire-settings: could not remember the choice: {e}");
            }
            self.apply(cx);
            return;
        }
        let Some((id, Page::Keyboard(page), Settings::Keyboard(k))) = self.shown() else {
            return;
        };
        match dialog {
            Some(Dialog::SavePreset(name)) => {
                let name = name.trim();
                if name.is_empty() {
                    return;
                }
                match core::save_key_preset(id, name, &page.current_keys(k)) {
                    Ok(()) => {
                        page.preset = Some(name.into());
                        self.toast(cx, true, format!("Preset “{name}” saved in Squire"));
                    }
                    Err(e) => self.toast(cx, false, format!("Not saved: {e}")),
                }
            }
            Some(Dialog::DeletePreset(name)) => {
                core::delete_key_preset(id, &name);
                page.preset = None;
            }
            _ => {}
        }
    }

    /// `--screenshot PATH ZONE`: the page and card of `zone`.
    fn show_zone(&mut self, zone: &str) {
        if zone == "firmware" {
            self.device = Some(FIRMWARE.into());
            return;
        }
        let has_zone = |page: &Page| match page {
            Page::Mouse(p) => p.caps.page_zones().iter().any(|(z, _)| z == zone),
            Page::Keyboard(p) => zone == "keyboard" || p.caps.zones().contains(&zone),
        };
        let id = self
            .models
            .iter()
            .map(|m| &m.id)
            .find(|id| self.pages.get(*id).is_some_and(has_zone));
        match id.cloned() {
            Some(id) => {
                self.device = Some(id);
                if zone != "keyboard" {
                    self.select_zone(zone);
                }
            }
            None => eprintln!("squire: no zone {zone}, the window as it opens"),
        }
    }

    /// `--screenshot PATH ZONE edit`: a sample edit, not sent.
    fn demo_edit(&mut self, zone: &str, flags: &[String]) {
        let has = |f: &str| flags.iter().any(|a| a == f);
        if !has("edit") {
            return;
        }
        if let Some((_, page, s)) = self.shown() {
            page.demo_edit(s, zone, flags);
        }
        self.bytes_unlocked = true;
        // per-key: the editor's rows instead of the bytes
        self.show_bytes = !has("nobytes") && !has("perkey");
    }

    /// Save the window as PNG and quit (off the UI thread, which has to answer meanwhile).
    fn capture(&self, path: String) {
        let window = self.window;
        std::thread::spawn(move || {
            let saved = win::capture(window)
                .and_then(|(data, w, h)| picture::bgra_png(data, w, h))
                .ok_or_else(|| "the window could not be captured".to_owned())
                .and_then(|png| std::fs::write(&path, png).map_err(|e| e.to_string()));
            match saved {
                Ok(()) => std::process::exit(0),
                Err(e) => {
                    eprintln!("squire: {path}: {e}");
                    std::process::exit(1);
                }
            }
        });
    }

    fn picture(&self, svg: String) -> Option<EncodedImage> {
        let mut last = self.drawing.borrow_mut();
        if last.as_ref().is_none_or(|(s, _)| *s != svg) {
            let png = picture::png(&svg, DRAWING_SCALE)?;
            *last = Some((svg, EncodedImage::new(png)));
        }
        last.as_ref().map(|(_, image)| image.clone())
    }
}

impl Component for SettingsWindow {
    type Input = Options;
    type Message = Message;

    fn create(options: &Options, cx: &ComponentContext<Self>) -> Self {
        let models = core::models();
        let pages = models
            .iter()
            .filter_map(|m| Some((m.id.clone(), Page::new(m)?)))
            .collect();
        let mut this = Self {
            options: options.clone(),
            models,
            pages,
            reading: Reading::default(),
            loading: false,
            device: None,
            window: 0,
            opening: None,
            capturing: None,
            applying: false,
            bytes_unlocked: false,
            show_bytes: false,
            toast: None,
            toasting: None,
            dialog: None,
            firmware: squire_io::firmware::load_state(),
            checking_firmware: false,
            firmware_error: None,
            drawing: RefCell::new(None),
        };
        this.refresh(cx);
        this.opening = Some(cx.set_timeout(Duration::from_millis(50), Message::Opening));
        this
    }

    fn update(&mut self, message: Message, cx: &ComponentContext<Self>) {
        match message {
            Message::Refresh => self.refresh(cx),
            Message::Loaded(reading) => {
                self.loaded(*reading);
                if let Some(shot) = self.options.screenshot.clone() {
                    if let Some(zone) = &shot.zone {
                        self.show_zone(zone);
                        self.demo_edit(zone, &shot.flags);
                    }
                    // time to lay out, load the picture and finish WinUI's entrance animations
                    self.capturing = Some(cx.set_timeout(Duration::from_millis(1200), Message::Capture));
                }
            }
            Message::Device(id) => {
                if id == FIRMWARE {
                    self.firmware = squire_io::firmware::load_state(); // the tray may have checked meanwhile
                }
                self.device = Some(id);
            }
            Message::Daily(on) => {
                if !self.options.demo {
                    squire_io::firmware::set_daily(on);
                }
                self.firmware.insert("daily".into(), on.into());
            }
            Message::CheckFirmware => {
                if !self.checking_firmware {
                    self.checking_firmware = true;
                    self.firmware_error = None;
                    let demo = self.options.demo;
                    // no toast for a new version: the page shows it (the check marks it as told, for the tray)
                    cx.spawn_background(move |_| Message::FirmwareChecked(firmware::check_now(demo).err()));
                }
            }
            Message::FirmwareChecked(error) => {
                self.checking_firmware = false;
                self.firmware_error = error;
                self.firmware = squire_io::firmware::load_state();
            }

            Message::Zone(zone) => self.select_zone(&zone),
            Message::Edit(device, change) => self.edit(&device, change),
            Message::Paint(x, y) => self.paint(x, y),
            Message::Nothing => {}
            Message::Revert => {
                if !self.applying {
                    if let Some((_, page, _)) = self.shown() {
                        page.revert();
                    }
                }
            }
            Message::Apply => self.apply(cx),
            Message::Applied(device, work, results) => self.applied(cx, &device, &work, &results),
            Message::ToastOver => self.toast = None,
            Message::Alt => self.bytes_unlocked = true,
            Message::ShowBytes(on) => self.show_bytes = on,
            Message::AskPresetName => self.ask_preset_name(),
            Message::PresetName(name) => {
                if let Some(Dialog::SavePreset(typed)) = &mut self.dialog {
                    *typed = name;
                }
            }
            Message::AskDeletePreset => {
                if let Some((_, Page::Keyboard(page), _)) = self.shown() {
                    self.dialog = page.preset.clone().map(Dialog::DeletePreset);
                }
            }
            Message::Answered(answer) => self.answered(cx, answer),
            Message::Report => {
                if let Some(device) = self.device.clone() {
                    let settings = self.reading.settings.get(&device);
                    if let Some((text, url)) = core::report(&device, settings, env!("SQUIRE_VERSION")) {
                        self.dialog = Some(Dialog::Report(text, url));
                    }
                }
            }
            // a request made before the window exists is dropped without a word: ask until the answer comes
            Message::Opening if self.window == 0 => {
                let _ = cx.run_window(|w| Message::Opened(w.as_raw() as isize));
                self.opening = Some(cx.set_timeout(Duration::from_millis(50), Message::Opening));
            }
            Message::Opening => self.opening = None,
            Message::Opened(window) => {
                self.window = window;
                win::set_icon(window);
            }
            Message::Capture if self.window == 0 => {
                self.capturing = Some(cx.set_timeout(Duration::from_millis(300), Message::Capture));
            }
            Message::Capture => {
                if let Some(shot) = &self.options.screenshot {
                    self.capture(shot.path.clone());
                }
            }
        }
    }

    fn view(&self, _: &Options, cx: &mut ViewContext<Self>) -> View {
        cx.window_title(TITLE);
        cx.window_visuals(
            WindowVisuals::new()
                .client_size(1290.0, 780.0)
                .backdrop(SystemBackdrop::Mica),
        );
        let window = NavigationView::new()
            .pane_display_mode(NavigationViewPaneDisplayMode::Left)
            .open_pane_length(260.0)
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .is_pane_toggle_button_visible(false)
            .is_settings_visible(false)
            .pane_title("Devices")
            .keyed_menu_items(self.sidebar())
            .keyed_footer_menu_items([KeyedView::new(
                FIRMWARE,
                NavigationViewItem::new()
                    .tag(FIRMWARE)
                    .is_selected(self.device.as_deref() == Some(FIRMWARE))
                    .icon(Icon::font(ICON_FIRMWARE))
                    .content("Firmware updates")
                    .automation_name("Firmware updates"),
            )])
            .pane_footer(
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .on_click(cx.message(Message::Refresh))
                    .content(icon_text(ICON_REFRESH, "Read devices again"))
                    .automation_name("Read devices again")
                    .is_enabled(!self.loading && !self.applying)
                    .margin(8.0),
            )
            .on_selected_tag_changed(cx.callback(|tag: Option<std::rc::Rc<str>>| {
                Message::Device(tag.map(|t| t.to_string()).unwrap_or_default())
            }))
            .content(self.content(cx));
        let alt = cx.message(Message::Alt);
        let unlocked = self.bytes_unlocked;
        let root = Border::new()
            .on_preview_key_down(RoutedCallback::new(move |key: KeyEventInfo| {
                if key.key == VirtualKey::MENU && !unlocked {
                    alt.call(());
                }
                false // Alt keeps its usual meaning
            }))
            .content(window);
        root.content_dialog(self.dialog(cx))
    }
}

impl SettingsWindow {
    fn sidebar(&self) -> Vec<KeyedView> {
        let listed = self.reading.listed(&self.models);
        listed
            .iter()
            .map(|m| {
                let line = pages::sidebar_text(self.reading.batteries.get(&m.id));
                let item = NavigationViewItem::new()
                    .tag(&m.id)
                    .is_selected(self.device.as_ref() == Some(&m.id))
                    .icon(Icon::font(match m.kind.as_str() {
                        "keyboard" => ICON_KEYBOARD,
                        "gamepad" => ICON_GAMEPAD,
                        _ => ICON_MOUSE,
                    }))
                    .content(
                        StackPanel::new()
                            .children((TextBlock::new().text(&m.name), small(&line)))
                            .margin(Thickness::xy(0.0, 6.0)),
                    )
                    .automation_name(format!("{}, {line}", m.name));
                KeyedView::new(m.id.as_str(), item)
            })
            .collect()
    }

    /// The page of the device shown, or what to do about it not being readable.
    fn content(&self, cx: &ViewContext<Self>) -> View {
        if self.device.as_deref() == Some(FIRMWARE) {
            return self.firmware_page(cx);
        }
        let shown = self.device.as_ref().and_then(|d| Some((d, self.pages.get(d)?)));
        let Some((device, page)) = shown else {
            return if self.loading {
                status("Reading devices…", "", true)
            } else {
                status(pages::NO_DEVICES.0, pages::NO_DEVICES.1, false)
            };
        };
        let battery = self.reading.batteries.get(device);
        let settings = self.reading.settings.get(device);
        let state = settings.map_or("not-found", status_of);
        if state != "ok" {
            if battery.is_some_and(|b| b.connection == "bluetooth" && b.percent.is_some()) {
                let (title, text) = pages::bluetooth_text(page.noun());
                return with_banner(pages::BLUETOOTH_BANNER, status(&title, &text, false));
            }
            let (title, text) = page.status_text(state);
            return status(&title, &text, false);
        }
        let Some(settings) = settings else {
            return status("Not read", "", false);
        };
        let model = self.models.iter().find(|m| m.id == *device);
        if let Some(model) = model.filter(|_| !page.has_settings()) {
            let (title, text) = pages::battery_only_text(model);
            return match pages::untested_banner(model) {
                Some(banner) => report_bar(cx, &banner, status(&title, &text, false)),
                None => with_banner(page.banner(), status(&title, &text, false)),
            };
        }
        let (stage, inspector) = match (page, settings) {
            (Page::Mouse(p), Settings::Mouse(s)) => (
                self.mouse_stage(cx, device, p, s, battery),
                self.mouse_inspector(cx, device, p, s, battery),
            ),
            (Page::Keyboard(p), Settings::Keyboard(k)) => (
                self.keyboard_stage(cx, device, p, k, battery),
                self.keyboard_inspector(cx, device, p, k, battery),
            ),
            _ => return status("Not read", "", false),
        };
        let editor = Grid::new().rows([GridLength::STAR, GridLength::Auto]).children((
            ScrollViewer::new()
                .content(inspector)
                .automation_name("Settings")
                .grid_row(0),
            self.apply_bar(cx, page, settings).grid_row(1),
        ));
        let body = Grid::new()
            .columns([GridLength::STAR, GridLength::Pixel(INSPECTOR_W)])
            .children((
                ScrollViewer::new()
                    .horizontal_scroll_bar_visibility(ScrollBarVisibility::Auto)
                    .content(stage)
                    .grid_column(0),
                editor.grid_column(1),
            ));
        // an untested model says so instead of the page's own banner, with a button for the device report
        match self
            .models
            .iter()
            .find(|m| m.id == *device)
            .and_then(pages::untested_banner)
        {
            Some(banner) if self.toast.is_none() => report_bar(cx, &banner, body.into()),
            banner => self.with_toast(cx, &banner.unwrap_or_else(|| page.banner().to_owned()), body.into()),
        }
    }

    /// The daily switch (off by default), the last result with the button to check now, and the versions.
    fn firmware_page(&self, cx: &ViewContext<Self>) -> View {
        let daily = ToggleSwitch::new()
            .is_on(firmware::daily(&self.firmware))
            .on_content("On")
            .off_content("Off")
            .on_toggled(cx.callback(Message::Daily))
            .automation_name("Check daily")
            .min_width(0.0);
        let line = if self.checking_firmware {
            "Checking…".to_owned()
        } else {
            firmware::status_line(&self.firmware, win::local_stamp)
        };
        let check = Button::new()
            .content("Check for new firmware")
            .on_click(cx.message(Message::CheckFirmware))
            .is_enabled(!self.checking_firmware);
        let error = self.firmware_error.as_deref().unwrap_or_default();
        let mut table = vec![table_row(
            ["Device", "Installed", "Published", "Status"].map(|t| small(t).into()),
        )];
        for r in firmware::found_rows(&self.models, &self.reading, &self.firmware) {
            let text = |t: &str| TextBlock::new().text(t).text_wrapping(TextWrapping::Wrap);
            let status = match r.status {
                Status::Update => text(&r.text).font_weight(FontWeight::SEMI_BOLD),
                Status::Unknown => text(&r.text).opacity(0.7),
                _ => text(&r.text),
            };
            table.push(table_row([
                text(&r.name).into(),
                text(&r.installed).into(),
                text(&r.published).into(),
                status.into(),
            ]));
        }
        let page = StackPanel::new()
            .spacing(4.0)
            .children((
                heading("Firmware updates"),
                small(firmware::DESCRIPTION).margin(Thickness::new(0.0, 0.0, 0.0, 6.0)),
                controls::card_row(
                    "Check daily",
                    "Squire in the tray checks and notifies once per new version",
                    daily,
                ),
                controls::card_row(&line, error, check),
                heading("Versions").margin(Thickness::new(0.0, 18.0, 0.0, 0.0)),
                small(&format!("{HOW_TO_UPDATE} Squire does not install firmware."))
                    .margin(Thickness::new(0.0, 0.0, 0.0, 6.0)),
                controls::card(StackPanel::new().spacing(12.0).children(table)),
            ))
            .max_width(760.0)
            .margin(Thickness::xy(32.0, 24.0));
        ScrollViewer::new().content(page).into()
    }

    /// What Apply will do, Revert and Apply, and the bytes when asked for.
    fn apply_bar(&self, cx: &ViewContext<Self>, page: &Page, s: &Settings) -> Border {
        let ready = !page.work(s).is_empty() && !self.applying;
        let line = if self.applying {
            "Applying…".to_owned()
        } else {
            page.apply_status(s)
        };
        let buttons = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                Button::new()
                    .content("Revert")
                    .on_click(cx.message(Message::Revert))
                    .is_enabled(ready),
                Button::new()
                    .style(ButtonStyle::Accent)
                    .content("Apply")
                    .on_click(cx.message(Message::Apply))
                    .is_enabled(ready && !self.loading),
            ));
        let mut row: Vec<View> = vec![buttons.grid_column(1).into()];
        if self.bytes_unlocked {
            row.push(
                ToggleButton::new()
                    .content("Show bytes")
                    .is_checked(self.show_bytes)
                    .on_is_checked_changed(cx.callback(|on: Option<bool>| Message::ShowBytes(on == Some(true))))
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .grid_column(0)
                    .tooltip("The packets Apply will send"),
            );
        }
        let mut lines: Vec<View> = vec![
            small(&line).into(),
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .children(row)
                .into(),
        ];
        if self.bytes_unlocked && self.show_bytes {
            let packets = page.planned(s);
            let text = if packets.is_empty() {
                "Nothing to send.".to_owned()
            } else {
                packets.join("\n")
            };
            let bytes = TextBlock::new()
                .text(text)
                .font_family("Consolas")
                .font_size(12.0)
                .text_wrapping(TextWrapping::Wrap)
                .is_text_selection_enabled(true);
            lines.push(
                ScrollViewer::new()
                    .content(bytes)
                    .automation_name("Bytes")
                    .max_height(170.0)
                    .into(),
            );
        }
        Border::new()
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
            .padding(Thickness::new(4.0, 12.0, 20.0, 16.0))
            .content(StackPanel::new().spacing(8.0).children(lines))
    }

    /// The page's banner, or for a moment what the last action did.
    fn with_toast(&self, cx: &ViewContext<Self>, banner: &str, content: View) -> View {
        let Some((good, text)) = &self.toast else {
            return with_banner(banner, content);
        };
        let bar = InfoBar::new()
            .severity(if *good {
                InfoBarSeverity::Success
            } else {
                InfoBarSeverity::Error
            })
            .is_closable(true)
            .on_closed(cx.message(Message::ToastOver))
            .message(text);
        below_bar(bar, content)
    }

    fn dialog(&self, cx: &ViewContext<Self>) -> ContentDialog {
        let dialog = ContentDialog::new()
            .is_open(self.dialog.is_some())
            .on_closed(cx.callback(Message::Answered));
        match &self.dialog {
            None => dialog,
            Some(Dialog::NotApplied(lines)) => dialog
                .title("Not applied")
                .content(TextBlock::new().text(lines).text_wrapping(TextWrapping::Wrap))
                .primary_button_text("")
                .close_button_text("OK")
                .default_button(ContentDialogButton::Close),
            Some(Dialog::SavePreset(name)) => dialog
                .title("Save key preset")
                .content(
                    StackPanel::new().spacing(12.0).children((
                        TextBlock::new()
                            .text(
                                "Stored by Squire on this computer, not on the keyboard. The same name replaces a \
                                 preset.",
                            )
                            .text_wrapping(TextWrapping::Wrap),
                        TextBox::new()
                            .placeholder_text("Name")
                            .text(name)
                            .on_text_changed(cx.callback(|t: std::rc::Rc<str>| Message::PresetName(t.to_string())))
                            .automation_name("Name"),
                    )),
                )
                .primary_button_text("Save")
                .is_primary_button_enabled(!name.trim().is_empty())
                .close_button_text("Cancel")
                .default_button(ContentDialogButton::Primary),
            Some(Dialog::DeletePreset(name)) => dialog
                .title(format!("Delete “{name}”?"))
                .content(TextBlock::new().text("Only the preset in Squire is deleted."))
                .primary_button_text("Delete")
                .is_primary_button_enabled(true)
                .close_button_text("Cancel")
                .default_button(ContentDialogButton::Close),
            Some(Dialog::Report(text, _)) => dialog
                .title(pages::REPORT_DIALOG.0)
                .content(
                    StackPanel::new().spacing(12.0).children((
                        TextBlock::new()
                            .text(pages::REPORT_DIALOG.1)
                            .text_wrapping(TextWrapping::Wrap),
                        ScrollViewer::new().max_height(320.0).content(
                            TextBlock::new()
                                .text(text)
                                .font_family("Cascadia Mono, Consolas")
                                .is_text_selection_enabled(true)
                                .text_wrapping(TextWrapping::Wrap),
                        ),
                    )),
                )
                .primary_button_text("Open on GitHub")
                .is_primary_button_enabled(true)
                .close_button_text("Close")
                .default_button(ContentDialogButton::Primary),
            Some(Dialog::Untested(device)) => {
                let (title, text) = self
                    .models
                    .iter()
                    .find(|m| m.id == *device)
                    .map(pages::untested_question)
                    .unwrap_or_default();
                dialog
                    .title(title)
                    .content(TextBlock::new().text(text).text_wrapping(TextWrapping::Wrap))
                    .primary_button_text(pages::UNTESTED_ACCEPT)
                    .is_primary_button_enabled(true)
                    .close_button_text("Cancel")
                    .default_button(ContentDialogButton::Close)
            }
        }
    }

    fn mouse_stage(
        &self,
        cx: &ViewContext<Self>,
        device: &str,
        page: &MousePage,
        s: &MouseSettings,
        battery: Option<&Battery>,
    ) -> View {
        // as it will be after Apply
        let s = &page.pending.preview(&page.caps, s);
        let card = |zone: &str, title: &str, width: f64| {
            let value = mouse_logic::zone_summary(&page.caps, s, zone);
            card(cx, zone, title, &value, width, page.selected == zone)
        };
        let art = mouse_drawing::layout(device).filter(|_| !self.options.plain);
        let (Some(art), Some(svg)) = (art, mouse_drawing::svg(device, s)) else {
            let zones = page.caps.page_zones();
            return plain_stage(&s.name, battery, zones.iter().map(|(z, t)| card(z, t, 190.0)).collect());
        };
        let mut stage = Stage::new(&s.name, battery);
        let (x, y, w, h) = art.drawing;
        if let Some(image) = self.picture(svg) {
            stage.picture(image, art.alt, x, y, w, h);
        }
        for &(zone, x, y, w) in art.lines {
            stage.line(zone == page.selected, f64::from(x), f64::from(y), f64::from(w), 1.0);
        }
        for &(zone, x, y, w, h) in art.hotspots {
            let (x, y, w, h) = (f64::from(x), f64::from(y), f64::from(w), f64::from(h));
            let title = mouse_logic::zone_title(zone);
            stage.hotspot(cx, zone, &title, zone == page.selected, (x, y, w, h));
        }
        for &(zone, x, y) in art.callouts {
            stage.put(
                card(zone, &mouse_logic::card_title(zone), 150.0),
                f64::from(x),
                f64::from(y),
            );
        }
        let chips = art.chips.iter().map(|z| card(z, &mouse_logic::card_title(z), 190.0));
        stage.chips("Click a highlighted part, or one of these:", chips.collect());
        stage.into()
    }

    fn keyboard_stage(
        &self,
        cx: &ViewContext<Self>,
        device: &str,
        page: &KeyboardPage,
        k: &KeyboardSettings,
        battery: Option<&Battery>,
    ) -> View {
        // as it will be after Apply
        let (k, light) = &keyboard_logic::preview(k, &page.pending, page.known.as_ref());
        let light = light.as_ref();
        let keys = keyboard_logic::shown_keys(&page.pending, page.keys_active.as_ref(), page.per_key_mode());
        let painting = page.per_key_mode() && page.selected == "kb_light";
        let card = |zone: &str, width: f64| {
            let value = page.summary(k, zone, light);
            card(
                cx,
                zone,
                keyboard_logic::zone_title(zone),
                &value,
                width,
                page.selected == zone,
            )
        };
        let zones = page.caps.zones();
        if self.options.plain || !drawings::has_drawing(device) {
            return plain_stage(&k.name, battery, zones.iter().map(|z| card(z, 190.0)).collect());
        }
        let mut stage = Stage::new(&k.name, battery);
        if let Some(svg) = drawings::gamepad::svg(device) {
            // a controller: a still picture, its settings as cards below
            use drawings::gamepad::{ALT, GP_H, GP_W, GP_Y};
            if let Some(image) = self.picture(svg) {
                stage.picture(image, ALT, (mouse_drawing::STAGE_W - GP_W) / 2, GP_Y, GP_W, GP_H);
            }
            stage.chips("Pick a setting:", zones.iter().map(|z| card(z, 190.0)).collect());
            return stage.into();
        }
        let (x, y) = ((mouse_drawing::STAGE_W - kb_drawing::KB_W) / 2, 230);
        if let Some(image) = self.picture(kb_drawing::keyboard_svg(&page.caps, k, light, keys)) {
            stage.picture(
                image,
                "Top view of the keyboard",
                x,
                y,
                kb_drawing::KB_W,
                kb_drawing::KB_H,
            );
        }
        if zones.contains(&"kb_light") {
            // the keys are the lighting zone: one hotspot over all of them, with a card above
            let (x, y, pad) = (f64::from(x), f64::from(y), kb_drawing::KB_PAD);
            let (w, h) = (f64::from(kb_drawing::KB_W), f64::from(kb_drawing::KB_H));
            let area = (x + pad - 4.0, y + pad - 4.0, w - 2.0 * pad + 8.0, h - 2.0 * pad + 8.0);
            let selected = page.selected == "kb_light";
            let middle = f64::from(mouse_drawing::STAGE_W) / 2.0;
            if painting {
                stage.canvas(cx, x, y, w, h);
            } else {
                stage.hotspot(cx, "kb_light", "Lighting", selected, area);
            }
            stage.line(selected, middle, y - 22.0, 1.0, 36.0);
            stage.put(card("kb_light", 170.0), middle - 85.0, y - 76.0);
        }
        let chips = zones.iter().filter(|z| **z != "kb_light").map(|z| card(z, 190.0));
        stage.chips("Click the keys, or one of these:", chips.collect());
        stage.into()
    }

    fn mouse_inspector(
        &self,
        cx: &ViewContext<Self>,
        device: &str,
        page: &MousePage,
        s: &MouseSettings,
        battery: Option<&Battery>,
    ) -> View {
        let zone = page.selected.as_str();
        let rows = self.rows(cx, device, zone);
        let facts: Vec<Row> = mouse_logic::device_rows(s).into_iter().map(Row::from).collect();
        inspector(
            &mouse_logic::zone_title(zone),
            mouse_logic::zone_kind(zone),
            rows.group(&editors::mouse_rows(page, s, battery)),
            rows.group(&facts),
        )
    }

    fn keyboard_inspector(
        &self,
        cx: &ViewContext<Self>,
        device: &str,
        page: &KeyboardPage,
        k: &KeyboardSettings,
        battery: Option<&Battery>,
    ) -> View {
        let zone = page.selected.as_str();
        let rows = self.rows(cx, device, zone);
        let drawn = !self.options.plain && drawings::has_drawing(device);
        let facts: Vec<Row> = keyboard_logic::device_rows(k)
            .into_iter()
            .map(|(title, value)| Row::from((title, value, String::new())))
            .collect();
        inspector(
            keyboard_logic::zone_title(zone),
            &editors::keyboard_note(page),
            rows.group(&editors::keyboard_rows(page, k, battery, drawn)),
            rows.group(&facts),
        )
    }

    fn rows<'a>(&self, cx: &'a ViewContext<Self>, device: &'a str, zone: &'a str) -> Rows<'a> {
        Rows {
            cx,
            device,
            zone,
            enabled: !self.applying,
        }
    }
}

/// The drawing with everything placed around it, in the drawings' coordinates.
struct Stage(Vec<View>);

impl Stage {
    fn new(name: &str, battery: Option<&Battery>) -> Self {
        let mut stage = Self(Vec::new());
        stage.put(stage_title(name, battery), 32.0, 24.0);
        stage
    }

    fn put(&mut self, view: impl Into<View>, x: f64, y: f64) {
        self.0
            .push(Border::new().content(view).canvas_left(x).canvas_top(y).into());
    }

    fn picture(&mut self, image: EncodedImage, name: &str, x: i32, y: i32, w: i32, h: i32) {
        let image = Image::new()
            .source_data(image)
            .automation_name(name)
            .width(f64::from(w))
            .height(f64::from(h));
        self.put(image, f64::from(x), f64::from(y));
    }

    fn line(&mut self, selected: bool, x: f64, y: f64, w: f64, h: f64) {
        self.put(Rectangle::new().fill(outline(selected)).width(w).height(h), x, y);
    }

    /// A clickable part of the drawing, outlined; the button inside the outline takes mouse, keyboard and Narrator.
    fn hotspot(
        &mut self,
        cx: &ViewContext<SettingsWindow>,
        zone: &str,
        title: &str,
        selected: bool,
        (x, y, w, h): (f64, f64, f64, f64),
    ) {
        let thickness = if selected { 2.0 } else { 1.0 };
        let button = Button::new()
            .style(ButtonStyle::Subtle)
            .on_click(cx.message(Message::Zone(zone.to_owned())))
            .content("")
            .automation_name(title)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Stretch);
        let spot = Border::new()
            .border_brush(outline(selected))
            .border_thickness(thickness)
            .corner_radius(10.0)
            .content(button)
            .width(w)
            .height(h);
        self.put(spot, x, y);
    }

    /// The keys as something to paint on: click or drag.
    fn canvas(&mut self, cx: &ViewContext<SettingsWindow>, x: f64, y: f64, w: f64, h: f64) {
        let paint = cx.callback(|p: PointerEventInfo| {
            if p.is_left_button_pressed {
                Message::Paint(p.x, p.y)
            } else {
                Message::Nothing
            }
        });
        let canvas = Border::new()
            .background(Color::transparent()) // without a background it would not see the pointer
            .pointer_cursor(InputSystemCursorShape::Cross)
            .capture_pointer_on_press(true)
            .on_pointer_pressed(paint.clone())
            .on_pointer_moved(paint)
            .content("")
            .automation_name("Keys to paint")
            .width(w)
            .height(h);
        self.put(canvas, x, y);
    }

    /// The row of cards below the drawing.
    fn chips(&mut self, hint: &str, chips: Vec<View>) {
        let row = StackPanel::new()
            .spacing(10.0)
            .children((
                small(hint).horizontal_alignment(HorizontalAlignment::Center),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(10.0)
                    .children(chips)
                    .horizontal_alignment(HorizontalAlignment::Center),
            ))
            .width(f64::from(mouse_drawing::STAGE_W) - 60.0);
        self.put(row, 30.0, 520.0);
    }
}

impl From<Stage> for View {
    fn from(stage: Stage) -> Self {
        Canvas::new()
            .children(stage.0)
            .width(f64::from(mouse_drawing::STAGE_W))
            .height(f64::from(mouse_drawing::STAGE_H))
            .horizontal_alignment(HorizontalAlignment::Center)
            .vertical_alignment(VerticalAlignment::Top)
            .into()
    }
}

/// The stage of a model without a drawing (or `--plain`): one card per zone, three in a row.
fn plain_stage(name: &str, battery: Option<&Battery>, cards: Vec<View>) -> View {
    let mut lines: Vec<View> = vec![stage_title(name, battery)];
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let line: Vec<View> = cards.by_ref().take(3).collect();
        lines.push(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(10.0)
                .children(line)
                .into(),
        );
    }
    StackPanel::new()
        .spacing(12.0)
        .children(lines)
        .margin(Thickness::xy(32.0, 24.0))
        .into()
}

/// The right column: the selected zone's editor, then the device's facts.
fn inspector(title: &str, note: &str, zone: View, device: View) -> View {
    StackPanel::new()
        .spacing(4.0)
        .children((
            heading(title),
            small(note).margin(Thickness::new(0.0, 0.0, 0.0, 6.0)),
            zone,
            heading("Device").margin(Thickness::new(0.0, 18.0, 0.0, 4.0)),
            device,
        ))
        .margin(Thickness::new(4.0, 20.0, 20.0, 20.0))
        .into()
}

/// A callout or chip: the zone's title and short value, outlined when it is the one shown on the right.
fn card(cx: &ViewContext<SettingsWindow>, zone: &str, title: &str, value: &str, width: f64, selected: bool) -> View {
    let text = StackPanel::new().children((
        TextBlock::new().text(title).font_weight(FontWeight::SEMI_BOLD),
        small(value)
            .text_wrapping(TextWrapping::NoWrap)
            .text_trimming(TextTrimming::CharacterEllipsis),
    ));
    let button = Button::new()
        .horizontal_content_alignment(HorizontalAlignment::Left)
        .padding(Thickness::xy(10.0, 4.0))
        .on_click(cx.message(Message::Zone(zone.to_owned())))
        .content(text)
        .automation_name(format!("{title}, {value}"))
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .vertical_alignment(VerticalAlignment::Stretch);
    Border::new()
        .border_brush(if selected {
            Brush::from(ThemeBrush::Accent)
        } else {
            Brush::from(Color::transparent())
        })
        .border_thickness(2.0)
        .corner_radius(6.0)
        .content(button)
        .width(width)
        .height(CARD_H)
        .into()
}

/// Device name and battery line, top left on the stage.
fn stage_title(name: &str, battery: Option<&Battery>) -> View {
    let mut lines: Vec<View> = vec![TextBlock::new()
        .text(name)
        .font_size(20.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .into()];
    if let Some((b, percent)) = battery.and_then(|b| Some((b, b.percent?))) {
        let charging = if b.charging { " · charging" } else { "" };
        lines.push(small(&format!("Battery {percent} %{charging}")).into());
    }
    StackPanel::new().spacing(4.0).children(lines).into()
}

/// A page with one message in the middle.
fn status(title: &str, text: &str, busy: bool) -> View {
    let mut lines: Vec<View> = Vec::new();
    if busy {
        lines.push(ProgressRing::new().is_active(true).width(32.0).height(32.0).into());
    }
    lines.push(heading(title).horizontal_alignment(HorizontalAlignment::Center).into());
    if !text.is_empty() {
        lines.push(
            TextBlock::new()
                .text(text)
                .text_wrapping(TextWrapping::Wrap)
                .text_alignment(TextAlignment::Center)
                .into(),
        );
    }
    StackPanel::new()
        .spacing(12.0)
        .children(lines)
        .max_width(460.0)
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Center)
        .into()
}

fn with_banner(text: &str, content: View) -> View {
    let bar = InfoBar::new()
        .severity(InfoBarSeverity::Informational)
        .is_closable(false)
        .message(text);
    below_bar(bar, content)
}

/// An untested model's banner with "Report…" beside it, above `content`.
fn report_bar(cx: &ViewContext<SettingsWindow>, text: &str, content: View) -> View {
    let bar = InfoBar::new()
        .severity(InfoBarSeverity::Informational)
        .is_closable(false)
        .is_open(true)
        .message(text);
    let button = Button::new()
        .content(pages::REPORT_BUTTON)
        .on_click(cx.message(Message::Report))
        .vertical_alignment(VerticalAlignment::Center)
        .margin(Thickness::new(12.0, 0.0, 0.0, 0.0));
    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .children((bar.grid_column(0), button.grid_column(1)))
                .margin(Thickness::new(20.0, 16.0, 20.0, 0.0))
                .grid_row(0),
            Border::new().content(content).grid_row(1),
        ))
        .into()
}

fn below_bar(bar: InfoBar, content: View) -> View {
    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            bar.is_open(true)
                .margin(Thickness::new(20.0, 16.0, 20.0, 0.0))
                .grid_row(0),
            Border::new().content(content).grid_row(1),
        ))
        .into()
}

/// One line of the firmware table: device, installed, published, status.
fn table_row(cells: [View; 4]) -> View {
    let columns = [3.0, 1.4, 1.4, 2.4].map(GridLength::Star);
    let cells: Vec<View> = cells
        .into_iter()
        .enumerate()
        .map(|(i, cell)| Border::new().content(cell).grid_column(i as i32).into())
        .collect();
    Grid::new().columns(columns).column_spacing(16.0).children(cells).into()
}

fn heading(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(16.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .text_wrapping(TextWrapping::Wrap)
}

/// Secondary text.
pub fn small(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(12.0)
        .text_wrapping(TextWrapping::Wrap)
        .opacity(0.7)
}

fn icon_text(icon: &str, text: &str) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(12.0)
        .children((FontIcon::new().glyph(icon).font_size(16.0), TextBlock::new().text(text)))
        .into()
}

/// A hotspot's outline and the lines to the callouts: the accent colour when selected, else a grey that shows on the
/// dark drawing and in both themes.
fn outline(selected: bool) -> Brush {
    if selected {
        ThemeBrush::Accent.into()
    } else {
        Color::argb(150, 140, 146, 156).into()
    }
}
