//! The two pages that are not a device: "Firmware updates" (pinned below the devices) and the ASUS motherboard
//! (read-only, after the devices).

use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};
use squire_core::firmware::{notice, Status, HOW_TO_UPDATE};
use squire_core::settings::Settings;
use squire_io::board::Board;

use super::Window;
use crate::core;
use crate::pages::{board, firmware};
use crate::widgets::{texture, value_row};

impl Window {
    /// The daily switch (off by default), the last result and the versions; the header bar button checks. The
    /// tray runs the daily check and notifies; both read the switch from firmware.json.
    pub(super) fn build_firmware_page(self: &Rc<Self>) -> gtk::Widget {
        let state = squire_io::firmware::load_state();
        let prefs = adw::PreferencesPage::new();
        let check = adw::PreferencesGroup::builder()
            .title("Firmware updates")
            .description(
                "Squire asks ASUS Gear Link (gearlink.asus.com) for the newest firmware of each device. It sends \
                 the device's USB product id, nothing else.",
            )
            .build();
        let daily = adw::SwitchRow::builder()
            .title("Check daily")
            .subtitle("Notifies once per new version")
            .active(firmware::daily(&state))
            .build();
        daily.connect_active_notify(|row| squire_io::firmware::set_daily(row.is_active()));
        check.add(&daily);
        let (checking, error) = {
            let st = self.state.borrow();
            (st.checking_firmware, st.firmware_error.clone())
        };
        // the last result; "Check for new firmware" is the header bar button on this page
        let title = if checking {
            "Checking…".to_owned()
        } else {
            firmware::status_line(&state, stamp)
        };
        let now = adw::ActionRow::builder()
            .title(title)
            .subtitle(error.unwrap_or_default())
            .build();
        if checking {
            now.add_suffix(&gtk::Spinner::builder().spinning(true).build());
        }
        check.add(&now);
        prefs.add(&check);

        let versions = adw::PreferencesGroup::builder()
            .title("Versions")
            .description(format!("{HOW_TO_UPDATE} Squire does not install firmware."))
            .build();
        let rows = {
            let st = self.state.borrow();
            let installed: HashMap<String, String> = st
                .reading
                .settings
                .iter()
                .filter_map(|(id, s)| {
                    let v = match s {
                        Settings::Mouse(m) => m.firmware.clone(),
                        Settings::Keyboard(k) => k.firmware.clone(),
                    };
                    v.map(|v| (id.clone(), v))
                })
                .collect();
            let mut rows = firmware::page_rows(&st.models, &state, &installed);
            if let Some(b) = &st.reading.board {
                rows.push(board::firmware_row(b)); // the motherboard's BIOS, display only
            }
            rows
        };
        versions.add(&firmware_table(&rows));
        prefs.add(&versions);
        prefs.upcast()
    }

    /// Check for new firmware: the tray's daily check, run now (the device lock serialises them); each new
    /// version is notified once and marked, so the tray does not notify it again.
    pub(super) fn check_firmware(self: &Rc<Self>) {
        {
            let mut st = self.state.borrow_mut();
            if st.checking_firmware {
                return;
            }
            st.checking_firmware = true;
            st.firmware_error = None;
        }
        self.render();
        let demo = self.options.demo;
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                if demo {
                    return Err("demo: nothing is sent".to_owned());
                }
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
            let error = match result {
                Ok((_, fresh)) => {
                    if let Some(notify) = this.notify.borrow().as_ref() {
                        for c in &fresh {
                            let (title, body) = notice(c);
                            notify(&title, &body, &format!("firmware-{}", c.device));
                        }
                    }
                    None
                }
                Err(e) => Some(format!("Check failed: {e}")),
            };
            {
                let mut st = this.state.borrow_mut();
                st.checking_firmware = false;
                st.firmware_error = error;
            }
            if this.state.borrow().device.as_deref() == Some(super::FIRMWARE) {
                this.render();
            } else {
                this.update_refresh_button();
            }
        });
    }

    /// Name, drawing and vendor (the BIOS version is on the firmware page); a link to OpenRGB for the board's
    /// lighting and sensors.
    pub(super) fn build_board_page(&self, b: &Board) -> gtk::Widget {
        let page = adw::StatusPage::builder()
            .title(&b.model)
            .description(board::DESCRIPTION)
            .paintable(&texture(&board::board_svg()))
            .build();
        let group = adw::PreferencesGroup::builder()
            .margin_start(12)
            .margin_end(12)
            .margin_top(8)
            .build();
        group.add(&value_row("Board vendor", &b.vendor));
        let hint = adw::ActionRow::builder()
            .title("Lighting and sensors")
            .subtitle("OpenRGB supports many ASUS boards")
            .use_markup(false)
            .build();
        hint.add_suffix(
            &gtk::LinkButton::builder()
                .uri(board::OPENRGB)
                .label("openrgb.org")
                .valign(gtk::Align::Center)
                .build(),
        );
        group.add(&hint);
        page.set_child(Some(&adw::Clamp::builder().maximum_size(460).child(&group).build()));
        page.upcast()
    }
}

/// firmware.json's time as the page shows it (local time).
fn stamp(seconds: f64) -> String {
    glib::DateTime::from_unix_local(seconds as i64)
        .and_then(|t| t.format("%Y-%m-%d %H:%M"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// Icon and style per row status: green check, yellow "updated elsewhere", accent "update available".
fn status_icon(status: Status) -> (&'static str, &'static str) {
    match status {
        Status::Ok => ("emblem-ok-symbolic", "success"),
        Status::Newer => ("dialog-information-symbolic", "warning"),
        Status::Update => ("software-update-available-symbolic", "accent"),
        Status::Unknown => ("content-loading-symbolic", "dim-label"),
    }
}

/// Device | Installed | Published | Status, the versions in their own columns.
fn firmware_table(rows: &[firmware::Row]) -> gtk::Frame {
    let grid = gtk::Grid::builder()
        .column_spacing(24)
        .row_spacing(10)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(14)
        .margin_end(14)
        .build();
    for (col, title) in ["Device", "Installed", "Published", "Status"].iter().enumerate() {
        let label = gtk::Label::builder().label(*title).xalign(0.0).build();
        label.add_css_class("caption-heading");
        label.add_css_class("dim-label");
        grid.attach(&label, col as i32, 0, 1, 1);
    }
    for (i, r) in rows.iter().enumerate() {
        let i = i as i32 + 1;
        grid.attach(
            &gtk::Label::builder().label(&r.name).xalign(0.0).hexpand(true).build(),
            0,
            i,
            1,
            1,
        );
        for (col, text) in [(1, &r.installed), (2, &r.published)] {
            let label = gtk::Label::builder().label(text).xalign(0.0).build();
            label.add_css_class("numeric");
            grid.attach(&label, col, i, 1, 1);
        }
        let (icon, style) = status_icon(r.status);
        let cell = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let image = gtk::Image::from_icon_name(icon);
        image.add_css_class(style);
        cell.append(&image);
        let text = gtk::Label::builder().label(&r.text).xalign(0.0).build();
        if r.status != Status::Ok {
            text.add_css_class(style);
        }
        cell.append(&text);
        grid.attach(&cell, 3, i, 1, 1);
    }
    let frame = gtk::Frame::builder().child(&grid).build();
    frame.add_css_class("view");
    frame
}
