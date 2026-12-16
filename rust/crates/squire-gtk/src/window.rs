//! The settings window (GTK 4 + libadwaita): devices on the left, the selected device drawn in the middle with
//! clickable zones, the zone's editor on the right with the apply bar below it. Same layout and behaviour as the
//! Python window; the spike has the mouse page (LED zones editable, the rest read-only) and a placeholder for the
//! keyboard.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use squire_core::battery::Battery;
use squire_core::session::WriteResult;
use squire_core::settings::{MouseSettings, Settings};

use crate::core::{self, Model, Reading};
use crate::drawing;
use crate::mouse::{self, MouseCaps, Pending};

/// Command-line switches the window takes.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Show protocol.json's captures; Apply sends nothing.
    pub demo: bool,
    /// The plain stage (cards, no drawing) for every model.
    pub plain: bool,
    /// `--screenshot PATH [ZONE] [edit] [bytes]`: save a PNG and quit.
    pub screenshot: Vec<String>,
}

/// Styles of the stage (the same as the Python window's).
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
.squire-bytes { font-family: monospace; font-size: 0.9em; }
";

/// One mouse page: its model's capabilities, the zone shown and the edits not sent yet.
struct MousePage {
    caps: MouseCaps,
    selected: String,
    pending: Pending,
}

/// What the window shows; changed on the GTK thread only.
#[derive(Default)]
struct State {
    models: Vec<Model>,
    reading: Reading,
    /// Model id of the page shown; `None`: no device found (or not read yet).
    device: Option<String>,
    mice: HashMap<String, MousePage>,
    loading: bool,
    applying: bool,
    /// "Show bytes" is shown once Alt was pressed while the window is open.
    bytes_unlocked: bool,
    rebuilding: bool,
}

/// The widgets an edit updates without rebuilding the page.
#[derive(Default)]
struct Live {
    drawing: Option<gtk::Picture>,
    value_labels: Vec<(String, gtk::Label)>,
    brightness_row: Option<adw::ActionRow>,
    color_row: Option<adw::ActionRow>,
    apply_label: Option<gtk::Label>,
    apply_button: Option<gtk::Button>,
    revert_button: Option<gtk::Button>,
    bytes_label: Option<gtk::Label>,
    bytes_toggle: Option<gtk::ToggleButton>,
}

/// The settings window.
pub struct Window {
    window: adw::ApplicationWindow,
    content_view: adw::ToolbarView,
    banner: adw::Banner,
    toasts: adw::ToastOverlay,
    refresh_button: gtk::Button,
    device_list: gtk::ListBox,
    options: Options,
    state: RefCell<State>,
    live: RefCell<Live>,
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
        let sidebar = adw::ToolbarView::new();
        sidebar.add_top_bar(&adw::HeaderBar::new());
        sidebar.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .child(&device_list)
                .vexpand(true)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .build(),
        ));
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
        let mice = models
            .iter()
            .filter(|m| m.kind == "mouse")
            .map(|m| {
                let caps = MouseCaps::of(&m.id);
                let selected = if caps.zones.iter().any(|z| z == "logo") {
                    "logo".to_owned()
                } else {
                    caps.page_zones().first().map(|z| z.0.clone()).unwrap_or_default()
                };
                (
                    m.id.clone(),
                    MousePage {
                        caps,
                        selected,
                        pending: Pending::default(),
                    },
                )
            })
            .collect();
        let this = Rc::new(Self {
            window,
            content_view,
            banner,
            toasts,
            refresh_button,
            device_list,
            options,
            state: RefCell::new(State {
                models,
                mice,
                ..Default::default()
            }),
            live: RefCell::default(),
        });

        let weak = Rc::downgrade(&this);
        this.refresh_button.connect_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                w.refresh();
            }
        });
        let weak = Rc::downgrade(&this);
        this.device_list.connect_row_selected(move |_, row| {
            let (Some(w), Some(row)) = (weak.upgrade(), row) else {
                return;
            };
            if w.state.borrow().rebuilding {
                return;
            }
            w.state.borrow_mut().device = Some(row.widget_name().to_string());
            w.render();
        });
        // Alt shows "Show bytes" until the window closes (a developer aid)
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
        self.refresh_button.set_sensitive(false);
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
        }
        self.refresh_button.set_sensitive(true);
        self.update_sidebar();
        self.render();
        if !self.options.screenshot.is_empty() {
            let this = Rc::clone(self);
            glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || this.capture());
        }
    }

    /// The devices a read found (incl. asleep, no access, Bluetooth only), in devices.json's order.
    fn listed(&self) -> Vec<Model> {
        let st = self.state.borrow();
        st.models
            .iter()
            .filter(|m| {
                st.reading.batteries.contains_key(&m.id)
                    || st
                        .reading
                        .settings
                        .get(&m.id)
                        .is_some_and(|s| status_of(s) != "not-found")
            })
            .cloned()
            .collect()
    }

    fn update_sidebar(&self) {
        let listed = self.listed();
        // the rows are built with the state released: selecting a row fires row-selected right away
        let (selected, rows) = {
            let mut st = self.state.borrow_mut();
            if !st.device.as_ref().is_some_and(|d| listed.iter().any(|m| &m.id == d)) {
                st.device = listed.first().map(|m| m.id.clone());
            }
            st.rebuilding = true;
            let rows: Vec<(Model, String)> = listed
                .iter()
                .map(|m| (m.clone(), sidebar_text(st.reading.batteries.get(&m.id))))
                .collect();
            (st.device.clone(), rows)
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
        self.state.borrow_mut().rebuilding = false;
    }

    // --- content ---------------------------------------------------------------------------------------------

    fn show_status(&self, title: &str, description: &str, icon: Option<&str>) {
        let page = adw::StatusPage::builder().title(title).description(description).build();
        match icon {
            Some(icon) => page.set_icon_name(Some(icon)),
            None => page.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&page)))),
        }
        self.content_view.set_content(Some(&page));
    }

    fn render(self: &Rc<Self>) {
        let (device, kind, settings, battery) = {
            let st = self.state.borrow();
            let Some(device) = st.device.clone() else {
                if !st.loading {
                    self.banner.set_revealed(false);
                    drop(st);
                    self.show_status(
                        "No devices found",
                        "Squire found no supported device. Plug in the Omni receiver or the USB cable, or connect \
                         a device over Bluetooth, then read again.",
                        Some("input-mouse-symbolic"),
                    );
                }
                return;
            };
            let kind = st
                .models
                .iter()
                .find(|m| m.id == device)
                .map(|m| m.kind.clone())
                .unwrap_or_default();
            (
                device.clone(),
                kind,
                st.reading.settings.get(&device).cloned(),
                st.reading.batteries.get(&device).cloned(),
            )
        };
        if kind != "mouse" {
            self.banner.set_revealed(false);
            self.show_status(
                "Keyboard page not in the spike",
                "Spike D ports the mouse page first; the keyboard page follows in the full port.",
                Some(icon_of(&kind)),
            );
            return;
        }
        self.banner.set_revealed(true);
        self.banner
            .set_title("Lights, DPI, sensor and power settings can be changed. Nothing is sent until you click Apply.");
        let Some(Settings::Mouse(s)) = settings else { return };
        if s.status != "ok" {
            if let Some(b) = battery
                .as_ref()
                .filter(|b| b.connection == "bluetooth" && b.percent.is_some())
            {
                let _ = b;
                self.banner
                    .set_title("Connected over Bluetooth: battery level only, no settings.");
                self.show_status(
                    "The mouse is connected over Bluetooth",
                    "Over Bluetooth Squire can only read the battery level. To change settings, connect the mouse \
                     through the Omni receiver or the USB cable, then read again.",
                    Some("input-mouse-symbolic"),
                );
                return;
            }
            let (title, text) = match s.status.as_str() {
                "asleep" | "no-response" => ("The mouse is asleep", "Move the mouse, then read again."),
                "no-access" => (
                    "No access to the receiver",
                    "Install the udev rule (see the README), then re-plug the receiver.",
                ),
                "not-found" => ("Mouse not found", "Plug in the Omni receiver or the USB cable."),
                other => ("Could not read the mouse", other),
            };
            self.show_status(title, text, Some("input-mouse-symbolic"));
            return;
        }
        *self.live.borrow_mut() = Live::default();
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let stage = self.build_stage(&device, &s, battery.as_ref());
        stage.set_halign(gtk::Align::Center);
        let stage_scroll = gtk::ScrolledWindow::builder().child(&stage).hexpand(true).build();
        stage_scroll.add_css_class("squire-stage");
        body.append(&stage_scroll);
        body.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.set_hexpand(false); // set explicitly: stops the editor's rows from widening the column
        column.set_size_request(360, -1);
        let inspector = gtk::ScrolledWindow::builder()
            .child(&self.build_inspector(&device, &s))
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        column.append(&inspector);
        column.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        column.append(&self.build_apply_bar());
        body.append(&column);
        self.content_view.set_content(Some(&body));
        self.update_preview();
    }

    // --- the stage: drawing, hotspots, callouts, chips --------------------------------------------------------

    fn select(self: &Rc<Self>, device: &str, zone: &str) {
        if let Some(page) = self.state.borrow_mut().mice.get_mut(device) {
            page.selected = zone.into();
        }
        self.render();
    }

    fn card(self: &Rc<Self>, device: &str, zone: &str, title: &str, value: &str, width: i32) -> gtk::Button {
        let selected = self.state.borrow().mice[device].selected == zone;
        let button = gtk::Button::new();
        button.add_css_class("card");
        button.add_css_class("squire-callout");
        if selected {
            button.add_css_class("selected");
        }
        button.set_size_request(width, -1);
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let t = gtk::Label::builder().label(title).xalign(0.0).build();
        t.add_css_class("heading");
        let v = gtk::Label::builder().label(value).xalign(0.0).wrap(true).build();
        v.add_css_class("dim-label");
        v.add_css_class("caption");
        bx.append(&t);
        bx.append(&v);
        button.set_child(Some(&bx));
        let (this, device, zone_owned) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        button.connect_clicked(move |_| this.select(&device, &zone_owned));
        self.live.borrow_mut().value_labels.push((zone.into(), v));
        button
    }

    fn build_stage(self: &Rc<Self>, device: &str, s: &MouseSettings, battery: Option<&Battery>) -> gtk::Widget {
        let (caps, selected, preview) = {
            let st = self.state.borrow();
            let page = &st.mice[device];
            (page.caps.clone(), page.selected.clone(), page.pending.preview(s))
        };
        let title = stage_title(&s.name, battery);
        if self.options.plain || !drawing::has_drawing(device) {
            let bx = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(16)
                .margin_top(24)
                .margin_start(32)
                .margin_end(32)
                .build();
            bx.set_size_request(drawing::STAGE_W - 64, -1);
            bx.append(&title);
            let hint = gtk::Label::builder()
                .label("Squire has no drawing of this model yet. Pick a setting:")
                .xalign(0.0)
                .build();
            hint.add_css_class("dim-label");
            bx.append(&hint);
            let flow = gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .max_children_per_line(3)
                .min_children_per_line(3)
                .column_spacing(10)
                .row_spacing(10)
                .homogeneous(true)
                .build();
            for (zone, card_title) in caps.page_zones() {
                flow.append(&self.card(
                    device,
                    &zone,
                    &card_title,
                    &mouse::zone_summary(&caps, &preview, &zone),
                    190,
                ));
            }
            bx.append(&flow);
            return bx.upcast();
        }
        let fixed = gtk::Fixed::new();
        fixed.set_size_request(drawing::STAGE_W, drawing::STAGE_H);
        fixed.put(&title, 32.0, 24.0);
        let (x, y, w, h) = drawing::DRAWING;
        let picture = gtk::Picture::for_paintable(&texture(&drawing::mouse_svg(&preview)));
        picture.set_size_request(w, h);
        picture.set_can_shrink(true);
        picture.set_alternative_text(Some("Top view of the mouse with its three light zones"));
        fixed.put(&picture, f64::from(x), f64::from(y));
        self.live.borrow_mut().drawing = Some(picture);
        for (zone, lx, ly, lw) in drawing::LINES {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            line.add_css_class("squire-line");
            if zone == selected {
                line.add_css_class("selected");
            }
            line.set_size_request(lw, 1);
            fixed.put(&line, f64::from(lx), f64::from(ly));
        }
        for (zone, hx, hy, hw, hh) in drawing::HOTSPOTS {
            let spot = gtk::Button::builder().tooltip_text(mouse::zone_title(zone)).build();
            spot.add_css_class("squire-hotspot");
            if zone == selected {
                spot.add_css_class("selected");
            }
            spot.update_property(&[gtk::accessible::Property::Label(&mouse::zone_title(zone))]);
            spot.set_size_request(hw, hh);
            let (this, device) = (Rc::clone(self), device.to_owned());
            spot.connect_clicked(move |_| this.select(&device, zone));
            fixed.put(&spot, f64::from(hx), f64::from(hy));
        }
        for (zone, cx, cy) in drawing::CALLOUTS {
            let card = self.card(
                device,
                zone,
                &mouse::card_title(zone),
                &mouse::zone_summary(&caps, &preview, zone),
                150,
            );
            fixed.put(&card, f64::from(cx), f64::from(cy));
        }
        let chips = gtk::Box::builder().spacing(10).halign(gtk::Align::Center).build();
        for zone in drawing::CHIPS {
            chips.append(&self.card(
                device,
                zone,
                &mouse::card_title(zone),
                &mouse::zone_summary(&caps, &preview, zone),
                190,
            ));
        }
        let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
        column.set_size_request(drawing::STAGE_W - 64, -1);
        let hint = gtk::Label::new(Some("Click a highlighted part, or one of these:"));
        hint.add_css_class("dim-label");
        column.append(&hint);
        column.append(&chips);
        fixed.put(&column, 32.0, 520.0);
        fixed.upcast()
    }

    // --- the inspector: the selected zone's editor, then the device's facts ------------------------------------

    fn build_inspector(self: &Rc<Self>, device: &str, s: &MouseSettings) -> gtk::Widget {
        let (caps, zone) = {
            let st = self.state.borrow();
            (st.mice[device].caps.clone(), st.mice[device].selected.clone())
        };
        let page = adw::PreferencesPage::new();
        page.set_hexpand(false);
        let group = adw::PreferencesGroup::builder()
            .title(mouse::zone_title(&zone))
            .description(mouse::zone_kind(&zone))
            .build();
        if caps.zones.contains(&zone) && s.leds.contains_key(&zone) {
            self.build_led_editor(device, &group, &zone, s);
        } else {
            for (title, value) in read_only_rows(&zone, s) {
                group.add(&value_row(&title, &value, None));
            }
        }
        page.add(&group);
        let info = adw::PreferencesGroup::builder().title("Device").build();
        info.add(&value_row(
            "Connection",
            if s.connection == "omni" {
                "Omni receiver"
            } else {
                "Wired"
            },
            None,
        ));
        let row = value_row("Profile", &s.profile.map_or("–".into(), |p| p.to_string()), None);
        row.set_subtitle("Squire reads the active profile only");
        info.add(&row);
        info.add(&value_row("Firmware", s.firmware.as_deref().unwrap_or("–"), None));
        if let Some(r) = &s.receiver_firmware {
            info.add(&value_row("Receiver firmware", r, None));
        }
        page.add(&info);
        page.upcast()
    }

    fn build_led_editor(self: &Rc<Self>, device: &str, group: &adw::PreferencesGroup, zone: &str, s: &MouseSettings) {
        let (caps, led, linked) = {
            let st = self.state.borrow();
            let page = &st.mice[device];
            (
                page.caps.clone(),
                page.pending.leds.get(zone).unwrap_or(&s.leds[zone]).clone(),
                page.pending.linked,
            )
        };
        let linkable = caps.write_modes.contains(&led.mode);
        let link = adw::SwitchRow::builder()
            .title("Same effect on all zones")
            .subtitle(if linkable {
                "One edit sets logo, scroll wheel and side light"
            } else {
                "Not for an effect Squire cannot write"
            })
            .active(linked && linkable)
            .sensitive(linkable)
            .build();
        let (this, dev, z) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        link.connect_active_notify(move |row| {
            let on = row.is_active();
            this.state.borrow_mut().mice.get_mut(&dev).expect("page").pending.linked = on;
            if on {
                this.edit(&dev, &z, |_| {}); // copy this zone to the others
            }
        });
        group.add(&link);

        let names: Vec<&str> = caps.write_modes.iter().map(|m| mouse::mode_name(m)).collect();
        let effect = adw::ComboRow::builder()
            .title("Effect")
            .model(&gtk::StringList::new(&names))
            .build();
        effect.set_selected(
            caps.write_modes
                .iter()
                .position(|m| *m == led.mode)
                .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32),
        );
        let (this, dev, z, modes) = (
            Rc::clone(self),
            device.to_owned(),
            zone.to_owned(),
            caps.write_modes.clone(),
        );
        effect.connect_selected_notify(move |row| {
            if let Some(mode) = modes.get(row.selected() as usize).cloned() {
                this.edit(&dev, &z, move |l| l.mode = mode.clone());
            }
        });
        group.add(&effect);

        let brightness_row = adw::ActionRow::builder().title("Brightness").build();
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
        scale.set_value(f64::from(led.brightness));
        scale.set_digits(0);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Right);
        scale.set_size_request(180, -1);
        for mark in [0.0, 25.0, 50.0, 75.0, 100.0] {
            scale.add_mark(mark, gtk::PositionType::Bottom, None);
        }
        let (this, dev, z) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        scale.connect_value_changed(move |sc| {
            let value = sc.value().round() as u8;
            this.edit(&dev, &z, move |l| l.brightness = value);
        });
        brightness_row.add_suffix(&scale);
        group.add(&brightness_row);

        let color_row = adw::ActionRow::builder().title("Color").build();
        let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
        button.set_valign(gtk::Align::Center);
        if let Ok(rgba) = gdk::RGBA::parse(&led.color) {
            button.set_rgba(&rgba);
        }
        let (this, dev, z) = (Rc::clone(self), device.to_owned(), zone.to_owned());
        button.connect_rgba_notify(move |b| {
            let c = b.rgba();
            let hex = format!(
                "#{:02x}{:02x}{:02x}",
                (c.red() * 255.0).round() as u8,
                (c.green() * 255.0).round() as u8,
                (c.blue() * 255.0).round() as u8
            );
            this.edit(&dev, &z, move |l| l.color = hex.clone());
        });
        color_row.add_suffix(&button);
        group.add(&color_row);
        let mut live = self.live.borrow_mut();
        live.brightness_row = Some(brightness_row);
        live.color_row = Some(color_row);
    }

    fn edit(self: &Rc<Self>, device: &str, zone: &str, change: impl Fn(&mut squire_core::settings::Led)) {
        {
            let mut st = self.state.borrow_mut();
            let Some(Settings::Mouse(s)) = st.reading.settings.get(device).cloned() else {
                return;
            };
            let page = st.mice.get_mut(device).expect("page");
            let caps = page.caps.clone();
            page.pending.edit(&caps, &s, zone, change);
        }
        self.update_preview();
    }

    /// After an edit: the drawing, the callouts and chips, the editor rows, then the apply bar.
    fn update_preview(&self) {
        let st = self.state.borrow();
        let Some(device) = st.device.clone() else { return };
        let (Some(page), Some(Settings::Mouse(s))) = (st.mice.get(&device), st.reading.settings.get(&device)) else {
            return;
        };
        let preview = page.pending.preview(s);
        let live = self.live.borrow();
        if let Some(picture) = &live.drawing {
            picture.set_paintable(Some(&texture(&drawing::mouse_svg(&preview))));
        }
        for (zone, label) in &live.value_labels {
            label.set_label(&mouse::zone_summary(&page.caps, &preview, zone));
        }
        if let Some(led) = preview.leds.get(&page.selected) {
            if let Some(row) = &live.brightness_row {
                row.set_visible(led.mode != "off");
            }
            if let Some(row) = &live.color_row {
                row.set_visible(mouse::shows_color(&led.mode));
            }
        }
        let dirty = !page.pending.changes(&page.caps, s).is_empty();
        if let Some(label) = &live.apply_label {
            label.set_label(&if st.applying {
                "Applying…".into()
            } else {
                mouse::apply_status(&page.caps, s, &page.pending)
            });
        }
        for button in [&live.apply_button, &live.revert_button].into_iter().flatten() {
            button.set_sensitive(dirty && !st.applying);
        }
        if let Some(label) = &live.bytes_label {
            let lines = mouse::planned_packets(&page.caps, s, &page.pending);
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
                if let Some(page) = st.mice.get_mut(&device) {
                    page.pending = Pending::default();
                }
            }
        }
        self.render();
    }

    /// Write each change and read it back; save once with the last, and only if all of them matched; stop at the
    /// first failure.
    fn apply(self: &Rc<Self>) {
        let (device, work, demo) = {
            let mut st = self.state.borrow_mut();
            let Some(device) = st.device.clone() else { return };
            let Some(Settings::Mouse(s)) = st.reading.settings.get(&device).cloned() else {
                return;
            };
            let page = &st.mice[&device];
            let keys = page.pending.changes(&page.caps, &s);
            if st.applying || keys.is_empty() {
                return;
            }
            let work: Vec<(String, squire_core::settings::Led)> =
                keys.iter().map(|k| (k.clone(), page.pending.leds[k].clone())).collect();
            st.applying = true;
            (device, work, self.options.demo)
        };
        self.refresh_button.set_sensitive(false);
        self.update_preview();
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            let dev = device.clone();
            let jobs = work.clone();
            let results = gio::spawn_blocking(move || {
                let mut results: Vec<(String, WriteResult)> = Vec::new();
                for (i, (zone, led)) in jobs.iter().enumerate() {
                    let save = i + 1 == jobs.len();
                    let result = if demo {
                        demo_result(save)
                    } else {
                        core::write(&dev, &mouse::led_edit(zone, led), save)
                    };
                    let ok = result.status == "ok";
                    results.push((zone.clone(), result));
                    if !ok {
                        break;
                    }
                }
                results
            })
            .await
            .unwrap_or_default();
            this.apply_done(&device, &work, results);
        });
    }

    fn apply_done(
        self: &Rc<Self>,
        device: &str,
        work: &[(String, squire_core::settings::Led)],
        results: Vec<(String, WriteResult)>,
    ) {
        let all_ok = results.len() == work.len() && results.iter().all(|(_, r)| r.status == "ok");
        let saved = all_ok && results.last().is_some_and(|(_, r)| r.saved);
        let mut failed = Vec::new();
        {
            let mut st = self.state.borrow_mut();
            st.applying = false;
            for (zone, result) in &results {
                if result.status == "ok" && saved {
                    let led = work
                        .iter()
                        .find(|(z, _)| z == zone)
                        .map(|(_, l)| l.clone())
                        .expect("written");
                    if let Some(Settings::Mouse(s)) = st.reading.settings.get_mut(device) {
                        s.leds.insert(zone.clone(), led);
                    }
                    st.mice.get_mut(device).expect("page").pending.leds.shift_remove(zone);
                } else {
                    failed.push((zone.clone(), result.clone()));
                }
            }
        }
        self.refresh_button.set_sensitive(true);
        if failed.is_empty() {
            let demo = if self.options.demo { " (demo, nothing sent)" } else { "" };
            self.toasts
                .add_toast(adw::Toast::new(&format!("Saved to the mouse{demo}")));
        } else {
            let body: Vec<String> = failed
                .iter()
                .map(|(zone, r)| format!("{}: {}", mouse::zone_title(zone), failure_text(r)))
                .collect();
            let dialog = adw::AlertDialog::new(Some("Not applied"), Some(&body.join("\n")));
            dialog.add_response("ok", "OK");
            dialog.present(Some(&self.window));
        }
        self.render();
    }

    // --- --screenshot ----------------------------------------------------------------------------------------

    /// `--screenshot PATH [ZONE] [edit] [bytes]`: select the zone, make a sample edit (not sent), save the window
    /// as PNG and quit (development aid, compared with the Python window's screenshots).
    fn capture(self: &Rc<Self>) {
        let args = self.options.screenshot.clone();
        let path = args[0].clone();
        let zone = args.get(1).cloned();
        // a mouse zone: show the mouse page first (as the Python window's --screenshot does)
        let mouse_id = self.state.borrow().mice.keys().next().cloned();
        if zone.is_some() && mouse_id.is_some() && self.state.borrow().device != mouse_id {
            self.state.borrow_mut().device = mouse_id;
            self.update_sidebar();
            self.render();
            let this = Rc::clone(self);
            glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || this.capture());
            return;
        }
        let device = self.state.borrow().device.clone();
        if let (Some(zone), Some(device)) = (&zone, &device) {
            let selected = self.state.borrow().mice.get(device).map(|p| p.selected.clone());
            if selected.as_ref().is_some_and(|s| s != zone) {
                self.select(device, zone);
                let this = Rc::clone(self);
                glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || this.capture());
                return;
            }
            let edited = self
                .state
                .borrow()
                .mice
                .get(device)
                .is_some_and(|p| !p.pending.leds.is_empty());
            if args.iter().any(|a| a == "edit") && !edited {
                self.edit(device, zone, |l| {
                    l.mode = "static".into();
                    l.brightness = 100;
                    l.color = "#3d8bff".into();
                });
                self.render();
                if let Some(t) = &self.live.borrow().bytes_toggle {
                    t.set_active(args.iter().any(|a| a == "bytes"));
                }
                let this = Rc::clone(self);
                glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || this.capture());
                return;
            }
        }
        let (w, h) = (self.window.width(), self.window.height());
        let snapshot = gtk::Snapshot::new();
        gtk::WidgetPaintable::new(Some(&self.window)).snapshot(&snapshot, f64::from(w), f64::from(h));
        if let (Some(node), Some(renderer)) = (snapshot.to_node(), self.window.renderer()) {
            match renderer.render_texture(node, None).save_to_png(&path) {
                Ok(()) => eprintln!("saved {path}"),
                Err(e) => eprintln!("squire-gtk: {path}: {e}"),
            }
        }
        if let Some(app) = self.window.application() {
            app.quit();
        }
    }
}

/// A settings read's status.
fn status_of(s: &Settings) -> &str {
    match s {
        Settings::Mouse(m) => &m.status,
        Settings::Keyboard(k) => &k.status,
    }
}

fn icon_of(kind: &str) -> &'static str {
    if kind == "keyboard" {
        "input-keyboard-symbolic"
    } else {
        "input-mouse-symbolic"
    }
}

fn connection_label(connection: &str) -> &str {
    match connection {
        "omni" => "Omni receiver",
        "wired" => "Wired",
        "bluetooth" => "Bluetooth",
        other => other,
    }
}

/// The line under a device's name in the sidebar.
fn sidebar_text(battery: Option<&Battery>) -> String {
    let Some(b) = battery else { return "not found".into() };
    match b.percent {
        None => match b.status.as_str() {
            "asleep" => "asleep".into(),
            "no-access" => "no access".into(),
            other => other.into(),
        },
        Some(p) => {
            format!(
                "{} · {p} %{}",
                connection_label(&b.connection),
                if b.charging { " · charging" } else { "" }
            )
        }
    }
}

fn texture(svg: &str) -> gdk::Texture {
    gdk::Texture::from_bytes(&glib::Bytes::from(svg.as_bytes())).expect("our own SVG loads")
}

/// Device name and battery line, top left on the stage.
fn stage_title(name: &str, battery: Option<&Battery>) -> gtk::Box {
    let bx = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let title = gtk::Label::builder().label(name).xalign(0.0).build();
    title.add_css_class("title-2");
    bx.append(&title);
    if let Some(percent) = battery.and_then(|b| b.percent) {
        let charging = battery.is_some_and(|b| b.charging);
        let line = gtk::Label::builder()
            .label(format!(
                "Battery {percent} %{}",
                if charging { " · charging" } else { "" }
            ))
            .xalign(0.0)
            .build();
        line.add_css_class("dim-label");
        bx.append(&line);
    }
    bx
}

/// A row with a selectable value on the right (and an optional widget before it).
fn value_row(title: &str, value: &str, suffix: Option<&gtk::Widget>) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    row.set_subtitle_selectable(true);
    if let Some(s) = suffix {
        row.add_suffix(s);
    }
    let label = gtk::Label::new(Some(value));
    label.set_selectable(true);
    row.add_suffix(&label);
    row
}

/// DPI, sensor and power as read (the spike edits the LED zones only).
fn read_only_rows(zone: &str, s: &MouseSettings) -> Vec<(String, String)> {
    let opt = |v: Option<String>| v.unwrap_or_else(|| "–".into());
    match zone {
        "dpi" => {
            let mut rows: Vec<(String, String)> = s
                .dpi
                .iter()
                .enumerate()
                .map(|(i, d)| (format!("Stage {}", i + 1), opt(d.map(|d| format!("{d} DPI")))))
                .collect();
            rows.push(("Active stage".into(), opt(s.dpi_stage.map(|v| v.to_string()))));
            rows.push(("Stages".into(), opt(s.dpi_stage_count.map(|v| v.to_string()))));
            rows
        }
        "sensor" => vec![
            ("Polling rate".into(), opt(s.polling_hz.map(|v| format!("{v} Hz")))),
            (
                "Angle snapping".into(),
                opt(s.angle_snapping.map(|v| if v { "On" } else { "Off" }.into())),
            ),
            ("Angle tuning".into(), opt(s.angle_tuning.map(|v| format!("{v}°")))),
            ("Lift-off distance".into(), opt(s.liftoff.clone())),
        ],
        "power" => vec![
            (
                "Power off".into(),
                s.power_off_minutes.map_or("Never".into(), |m| format!("After {m} min")),
            ),
            (
                "Low-battery warning".into(),
                opt(s.low_warning.map(|v| format!("{v} %"))),
            ),
        ],
        _ => vec![("Not read".into(), String::new())],
    }
}

fn demo_result(save: bool) -> WriteResult {
    WriteResult {
        status: "ok".into(),
        sent: Vec::new(),
        before: None,
        after: None,
        saved: save,
        message: "demo".into(),
        after_settings: None,
    }
}

fn failure_text(r: &WriteResult) -> String {
    match r.status.as_str() {
        "asleep" => "The mouse is asleep. Move it and click Apply again.".into(),
        "ok" => "Written to the mouse's memory but not saved (lost when it is switched off).".into(),
        "mismatch" => "The mouse did not take the new value (read back differs). Nothing was saved.".into(),
        "no-response" => "The mouse did not answer. Move it and click Apply again.".into(),
        other => format!("{other} {}", r.message),
    }
}

/// The swatch helper, kept for the read-only colour row of a zone Squire cannot write.
#[allow(dead_code)]
fn swatch(color: &str) -> gtk::Image {
    let image = gtk::Image::from_paintable(Some(&texture(&drawing::swatch_svg(color))));
    image.set_pixel_size(20);
    image.set_valign(gtk::Align::Center);
    image
}
