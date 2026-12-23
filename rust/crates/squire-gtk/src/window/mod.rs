//! The settings window (GTK 4 + libadwaita 1.4): devices on the left, the selected device drawn in the middle with
//! clickable zones, the zone's editor on the right with the apply bar below it. Generic over the pages (pages/):
//! the sidebar lists the devices a read found, a page shows a status when its device cannot be read, and Apply runs
//! the same way for each: write every change and read it back, save once with the last saved change and only if
//! all of them matched, stop at the first failure.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use indexmap::IndexMap;
use squire_core::session::WriteResult;
use squire_core::settings::Settings;

use crate::core::{self, status_of, Model, Reading};
use crate::pages::keyboard::Shown as KeyboardShown;
use crate::pages::{mouse::Shown, Page, Work};
use crate::widgets::icon_of;
use squire_ui::pages::{
    apply, battery_only_text, bluetooth_text, sidebar_text, untested_banner, untested_question, BLUETOOTH_BANNER,
    NO_DEVICES, REPORT_BUTTON, REPORT_DIALOG, UNTESTED_ACCEPT,
};

mod info;

/// Shows a notification: title, body, key (a newer one with the same key replaces it).
pub type Notify = Box<dyn Fn(&str, &str, &str)>;

/// The sidebar entry below the devices (not a model id).
pub const FIRMWARE: &str = "squire.firmware";
/// The ASUS motherboard, listed after the devices (read-only, not a model id).
pub const BOARD: &str = "squire.board";

/// Command-line switches the window takes.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Show protocol.json's captures; Apply sends nothing.
    pub demo: bool,
    /// The plain stage (cards, no drawing) for every model.
    pub plain: bool,
    /// `--screenshot PATH [ZONE] [edit] [nobytes]`: save a PNG and quit.
    pub screenshot: Vec<String>,
}

/// Styles of the stage.
pub const CSS: &str = "
.squire-stage { background: alpha(@view_fg_color, 0.03); }
.squire-hotspot { min-width: 0; min-height: 0; padding: 0; background: transparent; box-shadow: none;
  border: 2px dashed alpha(@view_fg_color, 0.45); border-radius: 12px; }
.squire-hotspot:hover { background: alpha(@accent_bg_color, 0.12); }
.squire-hotspot.selected { border: 2px solid @accent_bg_color; background: alpha(@accent_bg_color, 0.16); }
.squire-callout { padding: 8px 10px; border-radius: 8px; }
.squire-callout.selected { outline: 2px solid @accent_bg_color; outline-offset: -2px; }
.squire-line { min-height: 0; border-top: 1px dashed alpha(@view_fg_color, 0.45); }
.squire-line.selected { border-top: 1px solid @accent_bg_color; }
.squire-hotspot.outline-only.selected, .squire-hotspot.outline-only:hover { background: transparent; }
.squire-vline { min-width: 0; border-left: 1px dashed alpha(@view_fg_color, 0.45); }
.squire-vline.selected { border-left: 1px solid @accent_bg_color; }
.squire-bytes { font-family: monospace; font-size: 0.9em; }
";

/// What the window shows; changed on the GTK thread only, never borrowed across a GTK call that can fire a signal.
#[derive(Default)]
pub struct State {
    /// Every model, devices.json's order.
    pub models: Vec<Model>,
    /// The last read.
    pub reading: Reading,
    /// One page per model id.
    pub pages: IndexMap<String, Page>,
    /// Model id of the page shown; `None`: no device found (or not read yet).
    pub device: Option<String>,
    loading: bool,
    applying: bool,
    /// "Show bytes" is offered once Alt was pressed while the window is open.
    bytes_unlocked: bool,
    rebuilding: bool,
    checking_firmware: bool,
    /// Why the last check from this window failed.
    firmware_error: Option<String>,
}

/// The widgets an edit updates without rebuilding the page.
#[derive(Default)]
pub struct Live {
    pub(crate) drawing: Option<gtk::Picture>,
    pub(crate) value_labels: Vec<(String, gtk::Label)>,
    pub(crate) brightness_row: Option<adw::ActionRow>,
    pub(crate) color_row: Option<adw::ActionRow>,
    apply_label: Option<gtk::Label>,
    apply_button: Option<gtk::Button>,
    revert_button: Option<gtk::Button>,
    bytes_label: Option<gtk::Label>,
    bytes_toggle: Option<gtk::ToggleButton>,
}

/// The settings window.
pub struct Window {
    pub(crate) window: adw::ApplicationWindow,
    content_view: adw::ToolbarView,
    banner: adw::Banner,
    pub(crate) toasts: adw::ToastOverlay,
    refresh_button: gtk::Button,
    device_list: gtk::ListBox,
    firmware_list: gtk::ListBox,
    pub(crate) options: Options,
    /// Shows a notification (title, body, key): the process's notifier, set by main.
    pub notify: RefCell<Option<Notify>>,
    pub(crate) state: RefCell<State>,
    pub(crate) live: RefCell<Live>,
}

impl Window {
    /// Build the window and start the first read.
    pub fn new(app: &adw::Application, options: Options) -> Rc<Self> {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Squire")
            .default_width(1320)
            .default_height(800)
            .build();
        let content_view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let refresh_button = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Read devices again")
            .build();
        header.pack_start(&refresh_button);
        content_view.add_top_bar(&header);
        let banner = adw::Banner::new("Nothing is sent until you click Apply.");
        content_view.add_top_bar(&banner);

        let device_list = gtk::ListBox::new();
        device_list.add_css_class("navigation-sidebar");
        // "Firmware updates" pinned to the bottom, below a separator: stays put while the devices are read in
        let firmware_list = gtk::ListBox::new();
        firmware_list.add_css_class("navigation-sidebar");
        let firmware_row = adw::ActionRow::builder()
            .title("Firmware updates")
            .subtitle("Newest firmware from ASUS")
            .build();
        firmware_row.add_prefix(&gtk::Image::from_icon_name("software-update-available-symbolic"));
        firmware_row.set_widget_name(FIRMWARE);
        firmware_list.append(&firmware_row);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(
            &gtk::ScrolledWindow::builder()
                .child(&device_list)
                .vexpand(true)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        );
        column.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        column.append(&firmware_list);
        let sidebar = adw::ToolbarView::new();
        sidebar.add_top_bar(&adw::HeaderBar::new());
        sidebar.set_content(Some(&column));
        let split = adw::NavigationSplitView::builder()
            .min_sidebar_width(240.0)
            .max_sidebar_width(280.0)
            .build();
        split.set_sidebar(Some(&adw::NavigationPage::new(&sidebar, "Devices")));
        split.set_content(Some(&adw::NavigationPage::new(&content_view, "Settings")));
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        window.set_content(Some(&toasts));

        let models = core::models();
        let pages = models
            .iter()
            .filter_map(|m| Page::new(m).map(|p| (m.id.clone(), p)))
            .collect();
        let this = Rc::new(Self {
            window,
            content_view,
            banner,
            toasts,
            refresh_button,
            device_list,
            firmware_list,
            options,
            notify: RefCell::default(),
            state: RefCell::new(State {
                models,
                pages,
                ..Default::default()
            }),
            live: RefCell::default(),
        });

        let weak = Rc::downgrade(&this);
        // an untested model's banner: "Report…"
        this.banner.connect_button_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                w.show_report();
            }
        });
        let weak = Rc::downgrade(&this);
        // one button, the page's action: read the devices again, or (firmware page) check for new firmware
        this.refresh_button.connect_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                if w.state.borrow().device.as_deref() == Some(FIRMWARE) {
                    w.check_firmware();
                } else {
                    w.refresh();
                }
            }
        });
        // one selection across both lists
        for (list, other) in [
            (&this.device_list, &this.firmware_list),
            (&this.firmware_list, &this.device_list),
        ] {
            let weak = Rc::downgrade(&this);
            let other = other.clone();
            list.connect_row_selected(move |_, row| {
                let (Some(w), Some(row)) = (weak.upgrade(), row) else {
                    return;
                };
                // before the first read the firmware row is the only one, and the window's first focus selects it
                let first_read = {
                    let st = w.state.borrow();
                    if st.rebuilding {
                        return;
                    }
                    st.loading && st.device.is_none()
                };
                w.state.borrow_mut().rebuilding = true;
                if first_read {
                    if let Some(list) = row.parent().and_downcast::<gtk::ListBox>() {
                        list.unselect_all();
                    }
                    w.state.borrow_mut().rebuilding = false;
                    return;
                }
                other.unselect_all();
                {
                    let mut st = w.state.borrow_mut();
                    st.rebuilding = false;
                    st.device = Some(row.widget_name().to_string());
                }
                w.render();
            });
        }
        // Alt offers "Show bytes" until the window closes (a developer aid)
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&this);
        keys.connect_key_pressed(move |_, key, _, _| {
            if let Some(w) = weak.upgrade() {
                if matches!(key, gdk::Key::Alt_L | gdk::Key::Alt_R) && !w.state.borrow().bytes_unlocked {
                    w.state.borrow_mut().bytes_unlocked = true;
                    if let Some(t) = &w.live.borrow().bytes_toggle {
                        t.set_visible(true);
                    }
                }
            }
            glib::Propagation::Proceed
        });
        this.window.add_controller(keys);

        this.show_status(
            "Reading your devices…",
            "Squire reads the current settings. This takes about a second.",
            None,
        );
        this.refresh();
        this
    }

    /// Bring the window to the front.
    pub fn present(&self) {
        self.window.present();
    }

    /// The GTK window (to watch it close).
    pub fn gtk_window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    // --- reading ---------------------------------------------------------------------------------------------

    /// Read batteries and settings again, off the GTK thread.
    pub fn refresh(self: &Rc<Self>) {
        {
            let mut st = self.state.borrow_mut();
            if st.loading || st.applying {
                return;
            }
            st.loading = true;
        }
        self.update_refresh_button();
        let demo = self.options.demo;
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            let reading = gio::spawn_blocking(move || core::read(demo)).await.unwrap_or_default();
            this.loaded(reading);
        });
    }

    fn loaded(self: &Rc<Self>, reading: Reading) {
        {
            let mut st = self.state.borrow_mut();
            st.loading = false;
            st.reading = reading;
            let State { pages, reading, .. } = &mut *st;
            for (id, page) in pages.iter_mut() {
                if let Some(s) = reading.settings.get(id) {
                    page.loaded(s, self.options.demo);
                }
            }
        }
        self.update_sidebar();
        self.render();
        if !self.options.screenshot.is_empty() {
            self.capture_later(800);
        }
    }

    /// The devices a read found, in devices.json's order.
    fn listed(&self) -> Vec<Model> {
        let st = self.state.borrow();
        st.reading.listed(&st.models)
    }

    pub(crate) fn update_sidebar(&self) {
        let listed = self.listed();
        // the rows are built with the state released: selecting a row fires row-selected right away
        let (selected, rows, board) = {
            let mut st = self.state.borrow_mut();
            let keep = match st.device.as_deref() {
                Some(FIRMWARE) => true,
                Some(BOARD) => st.reading.board.is_some(),
                Some(d) => listed.iter().any(|m| m.id == d),
                None => false,
            };
            if !keep {
                st.device = listed.first().map(|m| m.id.clone());
            }
            st.rebuilding = true;
            let rows: Vec<(Model, String)> = listed
                .iter()
                .map(|m| (m.clone(), sidebar_text(st.reading.batteries.get(&m.id))))
                .collect();
            (st.device.clone(), rows, st.reading.board.clone())
        };
        while let Some(row) = self.device_list.row_at_index(0) {
            self.device_list.remove(&row);
        }
        for (model, subtitle) in &rows {
            let row = adw::ActionRow::builder().title(&model.name).subtitle(subtitle).build();
            row.add_prefix(&gtk::Image::from_icon_name(icon_of(&model.kind)));
            row.set_widget_name(&model.id);
            self.device_list.append(&row);
            if selected.as_ref() == Some(&model.id) {
                self.device_list.select_row(Some(&row));
            }
        }
        if rows.is_empty() {
            let label = gtk::Label::builder()
                .label("No devices found")
                .margin_top(12)
                .margin_bottom(12)
                .build();
            label.add_css_class("dim-label");
            self.device_list.append(
                &gtk::ListBoxRow::builder()
                    .child(&label)
                    .activatable(false)
                    .selectable(false)
                    .build(),
            );
        }
        if let Some(b) = board {
            let row = adw::ActionRow::builder()
                .title(&b.model)
                .subtitle(crate::pages::board::TITLE)
                .use_markup(false)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("application-x-firmware-symbolic"));
            row.set_widget_name(BOARD);
            self.device_list.append(&row);
            if selected.as_deref() == Some(BOARD) {
                self.device_list.select_row(Some(&row));
            }
        }
        // one selection across both lists
        if selected.as_deref() == Some(FIRMWARE) {
            self.firmware_list
                .select_row(self.firmware_list.row_at_index(0).as_ref());
        } else {
            self.firmware_list.unselect_all();
        }
        self.state.borrow_mut().rebuilding = false;
    }

    // --- content ---------------------------------------------------------------------------------------------

    /// A status page; without an icon a spinner (libadwaita 1.4 has no spinner paintable: a GTK spinner below).
    fn show_status(&self, title: &str, description: &str, icon: Option<&str>) {
        let page = adw::StatusPage::builder().title(title).description(description).build();
        match icon {
            Some(icon) => page.set_icon_name(Some(icon)),
            None => {
                let spinner = gtk::Spinner::builder()
                    .spinning(true)
                    .width_request(32)
                    .height_request(32)
                    .build();
                page.set_child(Some(&spinner));
            }
        }
        self.content_view.set_content(Some(&page));
    }

    /// The top bar button follows the page: Check for new firmware there, Read devices again elsewhere.
    fn update_refresh_button(&self) {
        let st = self.state.borrow();
        let firmware = st.device.as_deref() == Some(FIRMWARE);
        self.refresh_button.set_tooltip_text(Some(if firmware {
            "Check for new firmware"
        } else {
            "Read devices again"
        }));
        self.refresh_button.set_sensitive(if firmware {
            !st.checking_firmware
        } else {
            !(st.loading || st.applying)
        });
    }

    /// Rebuild the content for the device shown.
    pub(crate) fn render(self: &Rc<Self>) {
        self.update_refresh_button();
        self.banner.set_button_label(None); // "Report…" only on an untested model's page, below
        let shown = self.state.borrow().device.clone();
        if shown.as_deref() == Some(FIRMWARE) {
            self.banner.set_revealed(false);
            self.content_view.set_content(Some(&self.build_firmware_page()));
            return;
        }
        if shown.as_deref() == Some(BOARD) {
            let board = self.state.borrow().reading.board.clone();
            if let Some(b) = board {
                self.banner.set_revealed(true);
                self.banner.set_title(crate::pages::board::BANNER);
                self.content_view.set_content(Some(&self.build_board_page(&b)));
                return;
            }
        }
        let (device, settings, battery, noun, banner, keyboard) = {
            let st = self.state.borrow();
            let Some(device) = st.device.clone() else {
                let loading = st.loading;
                drop(st);
                if !loading {
                    self.banner.set_revealed(false);
                    self.show_status(NO_DEVICES.0, NO_DEVICES.1, Some("input-mouse-symbolic"));
                }
                return;
            };
            let Some(page) = st.pages.get(&device) else {
                return;
            };
            // an untested model says so instead of the page's own banner, with a button for the device report
            let untested = st.models.iter().find(|m| m.id == device).and_then(untested_banner);
            self.banner
                .set_button_label(untested.is_some().then_some(REPORT_BUTTON));
            let banner = untested.unwrap_or_else(|| page.banner().to_owned());
            (
                device.clone(),
                st.reading.settings.get(&device).cloned(),
                st.reading.batteries.get(&device).cloned(),
                page.noun(),
                banner,
                matches!(page, Page::Keyboard(_)),
            )
        };
        self.banner.set_revealed(true);
        self.banner.set_title(&banner);
        let icon = icon_of(noun);
        let status = settings.as_ref().map_or("not-found", status_of).to_owned();
        if status != "ok" {
            // no settings over Bluetooth (no vendor HID collection there), but the device is connected: say so
            if battery
                .as_ref()
                .is_some_and(|b| b.connection == "bluetooth" && b.percent.is_some())
            {
                self.banner.set_title(BLUETOOTH_BANNER);
                let (title, text) = bluetooth_text(noun);
                self.show_status(&title, &text, Some(icon));
                return;
            }
            let (title, text) = self.state.borrow().pages[&device].status_text(&status);
            self.show_status(&title, &text, Some(icon));
            return;
        }
        let only_battery = {
            let st = self.state.borrow();
            let model = st.models.iter().find(|m| m.id == device).cloned();
            model.filter(|_| !st.pages[&device].has_settings())
        };
        if let Some(model) = only_battery {
            let (title, text) = battery_only_text(&model);
            self.show_status(&title, &text, Some(icon));
            return;
        }
        *self.live.borrow_mut() = Live::default();
        let (stage, inspector) = match settings {
            Some(Settings::Keyboard(settings)) if keyboard => {
                let shown = KeyboardShown {
                    device: device.clone(),
                    settings,
                    battery,
                };
                (self.keyboard_stage(&shown), self.keyboard_inspector(&shown))
            }
            Some(Settings::Mouse(settings)) => {
                let shown = Shown {
                    device: device.clone(),
                    settings,
                    battery,
                };
                (self.mouse_stage(&shown), self.mouse_inspector(&shown))
            }
            _ => return,
        };
        self.content_view
            .set_content(Some(&self.page_layout(&stage, &inspector)));
        self.update_preview();
    }

    /// Stage on the left (scrolls), the inspector and the apply bar in a fixed-width column on the right.
    fn page_layout(self: &Rc<Self>, stage: &gtk::Widget, inspector: &gtk::Widget) -> gtk::Box {
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        stage.set_halign(gtk::Align::Center);
        let stage_scroll = gtk::ScrolledWindow::builder().child(stage).hexpand(true).build();
        stage_scroll.add_css_class("squire-stage");
        body.append(&stage_scroll);
        body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.set_hexpand(false); // set explicitly: stops the editor's rows from widening the column
        column.set_size_request(360, -1);
        let scroll = gtk::ScrolledWindow::builder()
            .child(inspector)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        column.append(&scroll);
        column.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        column.append(&self.build_apply_bar());
        body.append(&column);
        body
    }

    /// After an edit: the page's drawing and cards, then the apply bar (status, buttons, planned bytes).
    pub(crate) fn update_preview(&self) {
        let Some(device) = self.state.borrow().device.clone() else {
            return;
        };
        self.mouse_preview(&device);
        self.keyboard_preview(&device);
        let st = self.state.borrow();
        let (Some(page), Some(s)) = (st.pages.get(&device), st.reading.settings.get(&device)) else {
            return;
        };
        let live = self.live.borrow();
        let dirty = !page.work(s).is_empty();
        if let Some(label) = &live.apply_label {
            label.set_label(&if st.applying {
                "Applying…".into()
            } else {
                page.apply_status(s)
            });
        }
        for button in [&live.apply_button, &live.revert_button].into_iter().flatten() {
            button.set_sensitive(dirty && !st.applying);
        }
        if let Some(label) = &live.bytes_label {
            let lines = page.planned(s);
            label.set_label(&if lines.is_empty() {
                "Nothing to send.".into()
            } else {
                lines.join("\n")
            });
        }
    }

    // --- apply bar and Apply -----------------------------------------------------------------------------------

    fn build_apply_bar(self: &Rc<Self>) -> gtk::Widget {
        let bar = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        let label = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(40).build();
        label.add_css_class("dim-label");
        label.add_css_class("caption");
        bar.append(&label);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let toggle = gtk::ToggleButton::builder()
            .label("Show bytes")
            .tooltip_text("The packets Apply will send")
            .visible(self.state.borrow().bytes_unlocked)
            .build();
        // hidden unless unlocked (Alt); stays visible while on, so it can be turned off again
        toggle.connect_active_notify(|b| {
            if b.is_active() {
                b.set_visible(true);
            }
        });
        buttons.append(&toggle);
        buttons.append(&gtk::Box::builder().hexpand(true).build());
        let revert = gtk::Button::with_label("Revert");
        let this = Rc::clone(self);
        revert.connect_clicked(move |_| this.revert());
        let apply = gtk::Button::with_label("Apply");
        apply.add_css_class("suggested-action");
        let this = Rc::clone(self);
        apply.connect_clicked(move |_| this.apply());
        buttons.append(&revert);
        buttons.append(&apply);
        bar.append(&buttons);
        let bytes = gtk::Label::builder()
            .xalign(0.0)
            .selectable(true)
            .wrap(true)
            .max_width_chars(40)
            .build();
        bytes.add_css_class("squire-bytes");
        let revealer = gtk::Revealer::builder().child(&bytes).build();
        toggle.bind_property("active", &revealer, "reveal-child").build();
        bar.append(&revealer);
        let mut live = self.live.borrow_mut();
        live.apply_label = Some(label);
        live.apply_button = Some(apply);
        live.revert_button = Some(revert);
        live.bytes_label = Some(bytes);
        live.bytes_toggle = Some(toggle);
        bar.upcast()
    }

    fn revert(self: &Rc<Self>) {
        {
            let mut st = self.state.borrow_mut();
            if let Some(device) = st.device.clone() {
                if let Some(page) = st.pages.get_mut(&device) {
                    page.revert();
                }
            }
        }
        self.render();
    }

    /// Write each change and read it back; save once with the last saved one, and only if all of them matched;
    /// stop at the first failure (nothing more is written, nothing saved). Unsaved changes go after the saved ones.
    /// An untested write the user has not accepted for this model is asked about first.
    fn apply(self: &Rc<Self>) {
        let (device, work, model) = {
            let st = self.state.borrow();
            let Some(device) = st.device.clone() else {
                return;
            };
            let (Some(page), Some(s)) = (st.pages.get(&device), st.reading.settings.get(&device)) else {
                return;
            };
            let work = apply::ordered(page.work(s));
            if st.applying || work.is_empty() {
                return;
            }
            let model = st.models.iter().find(|m| m.id == device).cloned();
            (device, work, model)
        };
        match model {
            Some(model) if apply::needs_acceptance(&device, &work, self.options.demo) => {
                let (title, text) = untested_question(&model);
                let dialog = adw::MessageDialog::new(Some(&self.window), Some(&title), Some(&text));
                dialog.add_response("cancel", "Cancel");
                dialog.add_response("accept", UNTESTED_ACCEPT);
                dialog.set_response_appearance("accept", adw::ResponseAppearance::Destructive);
                dialog.set_default_response(Some("cancel"));
                dialog.set_close_response("cancel");
                let this = Rc::clone(self);
                dialog.connect_response(None, move |_, response| {
                    if response == "accept" {
                        if let Err(e) = core::accept_untested(&device) {
                            // accepted for this run all the same; only the next run will ask again
                            eprintln!("squire: could not remember the choice: {e}");
                        }
                        this.write(device.clone(), work.clone());
                    }
                });
                dialog.present();
            }
            _ => self.write(device, work),
        }
    }

    /// The device report of the model shown: the text to check, Copy, and "Open on GitHub" (the browser opens the
    /// prefilled issue form; Squire sends nothing).
    fn show_report(self: &Rc<Self>) {
        let (device, settings) = {
            let st = self.state.borrow();
            let Some(device) = st.device.clone() else { return };
            let settings = st.reading.settings.get(&device).cloned();
            (device, settings)
        };
        let Some((text, url)) = core::report(&device, settings.as_ref(), env!("SQUIRE_VERSION")) else {
            return;
        };
        let (title, body) = REPORT_DIALOG;
        let dialog = adw::MessageDialog::new(Some(&self.window), Some(title), Some(body));
        let view = gtk::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .build();
        view.buffer().set_text(&text);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&view)
            .min_content_height(280)
            .min_content_width(560)
            .build();
        dialog.set_extra_child(Some(&scroll));
        dialog.add_response("close", "Close");
        dialog.add_response("copy", "Copy");
        dialog.add_response("open", "Open on GitHub");
        dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("open"));
        dialog.set_close_response("close");
        let window = self.window.clone();
        dialog.connect_response(None, move |_, response| match response {
            "copy" => window.clipboard().set_text(&text),
            "open" => {
                if let Err(e) = gio::AppInfo::launch_default_for_uri(&url, None::<&gio::AppLaunchContext>) {
                    eprintln!("squire: could not open the browser: {e}");
                }
            }
            _ => {}
        });
        dialog.present();
    }

    /// Apply's writes, off the main thread.
    fn write(self: &Rc<Self>, device: String, work: Vec<Work>) {
        {
            let mut st = self.state.borrow_mut();
            if st.applying {
                return;
            }
            st.applying = true;
        }
        self.update_refresh_button();
        self.update_preview();
        let demo = self.options.demo;
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            let (dev, jobs) = (device.clone(), work.clone());
            let results = gio::spawn_blocking(move || apply::write_all(&dev, &jobs, demo))
                .await
                .unwrap_or_default();
            this.apply_done(&device, &work, results);
        });
    }

    fn apply_done(self: &Rc<Self>, device: &str, work: &[Work], results: Vec<WriteResult>) {
        let outcome = {
            let mut st = self.state.borrow_mut();
            st.applying = false;
            let State { pages, reading, .. } = &mut *st;
            let (Some(page), Some(s)) = (pages.get_mut(device), reading.settings.get_mut(device)) else {
                return;
            };
            apply::finish(page, s, work, &results)
        };
        self.update_refresh_button();
        match outcome {
            Ok(success) => {
                let demo = if self.options.demo { " (demo, nothing sent)" } else { "" };
                self.toasts.add_toast(adw::Toast::new(&format!("{success}{demo}")));
            }
            Err(failure_lines) => {
                let dialog =
                    adw::MessageDialog::new(Some(&self.window), Some("Not applied"), Some(&failure_lines.join("\n")));
                dialog.add_response("ok", "OK");
                dialog.present();
            }
        }
        self.render();
    }

    // --- --screenshot ----------------------------------------------------------------------------------------

    fn capture_later(self: &Rc<Self>, millis: u64) {
        let this = Rc::clone(self);
        glib::timeout_add_local_once(Duration::from_millis(millis), move || this.capture());
    }

    /// A sample edit for `--screenshot`, not sent. True when the page changed.
    fn demo_edit(&self, device: &str, zone: &str, flags: &[String]) -> bool {
        let mut st = self.state.borrow_mut();
        let State { pages, reading, .. } = &mut *st;
        match (pages.get_mut(device), reading.settings.get(device)) {
            (Some(page), Some(s)) => page.demo_edit(s, zone, flags),
            _ => false,
        }
    }

    /// `--screenshot PATH [ZONE] [edit] [nobytes]`: select the zone's page and zone, make a sample edit (not sent),
    /// save the window as PNG and quit (development aid; tools/linux-ui-screenshots.sh takes every view).
    fn capture(self: &Rc<Self>) {
        let args = self.options.screenshot.clone();
        let path = args[0].clone();
        // the firmware page (the last check from firmware.json), the motherboard page (--demo: the sample board)
        if let Some(page @ (FIRMWARE | BOARD)) = args.get(1).map(|z| match z.as_str() {
            "firmware" => FIRMWARE,
            "board" => BOARD,
            _ => "",
        }) {
            if self.state.borrow().device.as_deref() != Some(page) {
                self.state.borrow_mut().device = Some(page.to_owned());
                self.update_sidebar();
                self.render();
                return self.capture_later(400);
            }
        } else if let Some(zone) = args.get(1) {
            let wanted = {
                let st = self.state.borrow();
                let kind = if zone == "keyboard" || zone.starts_with("kb_") {
                    "keyboard"
                } else {
                    "mouse"
                };
                st.models.iter().find(|m| m.kind == kind).map(|m| m.id.clone())
            };
            if wanted.is_some() && self.state.borrow().device != wanted {
                self.state.borrow_mut().device = wanted;
                self.update_sidebar();
                self.render();
                return self.capture_later(400);
            }
            let device = wanted.unwrap_or_default();
            // a zone of the mouse page not selected yet (firmware, board: not ported, the window as it is)
            let mouse_zone = matches!(self.state.borrow().pages.get(&device),
                Some(Page::Mouse(p)) if p.selected != *zone && p.caps.page_zones().iter().any(|(z, _)| z == zone));
            if mouse_zone {
                self.select_mouse_zone(&device, zone);
                return self.capture_later(400);
            }
            // a keyboard card not selected yet
            let keyboard_zone = matches!(self.state.borrow().pages.get(&device),
                Some(Page::Keyboard(p)) if zone.starts_with("kb_") && p.selected != *zone);
            if keyboard_zone {
                self.select_keyboard_zone(&device, zone);
                return self.capture_later(400);
            }
            let edit = args.iter().any(|a| a == "edit");
            if zone == "keyboard" && edit && self.demo_edit(&device, zone, &args[2..]) {
                self.render();
                if let Some(t) = &self.live.borrow().bytes_toggle {
                    // per-key: the editor's rows instead of the bytes
                    t.set_active(!args.iter().any(|a| a == "nobytes" || a == "perkey"));
                }
                return self.capture_later(600);
            }
            if zone != "keyboard" && edit && self.demo_edit(&device, zone, &args[2..]) {
                self.render();
                if let Some(t) = &self.live.borrow().bytes_toggle {
                    t.set_active(!args.iter().any(|a| a == "nobytes"));
                }
                return self.capture_later(600);
            }
        }
        let (w, h) = (self.window.width(), self.window.height());
        let snapshot = gtk::Snapshot::new();
        gtk::WidgetPaintable::new(Some(&self.window)).snapshot(&snapshot, f64::from(w), f64::from(h));
        if let (Some(node), Some(renderer)) = (snapshot.to_node(), self.window.renderer()) {
            match renderer.render_texture(node, None).save_to_png(&path) {
                Ok(()) => eprintln!("saved {path}"),
                Err(e) => eprintln!("squire-gear: {path}: {e}"),
            }
        }
        if let Some(app) = self.window.application() {
            app.quit();
        }
    }
}
