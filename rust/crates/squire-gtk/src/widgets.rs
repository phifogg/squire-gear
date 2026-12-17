//! GTK helpers the window, pages and editors share.

use adw::prelude::*;
use gtk::{gdk, glib};
use squire_core::battery::Battery;

/// A texture from our own SVG text.
pub fn texture(svg: &str) -> gdk::Texture {
    gdk::Texture::from_bytes(&glib::Bytes::from(svg.as_bytes())).expect("our own SVG loads")
}

/// The symbolic icon of a device kind.
pub fn icon_of(kind: &str) -> &'static str {
    if kind == "keyboard" {
        "input-keyboard-symbolic"
    } else {
        "input-mouse-symbolic"
    }
}

/// "Omni receiver", "Wired", "Bluetooth".
pub fn connection_label(connection: &str) -> &str {
    match connection {
        "omni" => "Omni receiver",
        "wired" => "Wired",
        "bluetooth" => "Bluetooth",
        other => other,
    }
}

/// The line under a device's name in the sidebar.
pub fn sidebar_text(battery: Option<&Battery>) -> String {
    let Some(b) = battery else {
        return "not found".into();
    };
    match b.percent {
        None => match b.status.as_str() {
            "asleep" => "asleep".into(),
            "no-access" => "no access".into(),
            other => other.into(),
        },
        Some(p) => format!(
            "{} · {p} %{}",
            connection_label(&b.connection),
            if b.charging { " · charging" } else { "" }
        ),
    }
}

/// Device name and battery line, top left on the stage.
pub fn stage_title(name: &str, battery: Option<&Battery>) -> gtk::Box {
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

/// A row with a selectable value on the right.
pub fn value_row(title: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    row.set_subtitle_selectable(true);
    let label = gtk::Label::new(Some(value));
    label.set_selectable(true);
    row.add_suffix(&label);
    row
}

/// A callout or chip: title + short value; returns the button and the value label (updated after edits).
pub fn card(title: &str, value: &str, width: i32, selected: bool) -> (gtk::Button, gtk::Label) {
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
    (button, v)
}

/// The stage of a model without a drawing: name and battery, then one card per setting.
pub fn plain_stage(title: &gtk::Box, cards: &[gtk::Button], width: i32) -> gtk::Widget {
    let bx = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(16)
        .margin_top(24)
        .margin_start(32)
        .margin_end(32)
        .build();
    bx.set_size_request(width - 64, -1);
    bx.append(title);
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
    for c in cards {
        flow.append(c);
    }
    bx.append(&flow);
    bx.upcast()
}

/// The hint and the chips below a drawing.
pub fn chip_row(hint: &str, chips: &[gtk::Button], width: i32) -> gtk::Box {
    let row = gtk::Box::builder().spacing(10).halign(gtk::Align::Center).build();
    for chip in chips {
        row.append(chip);
    }
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    column.set_size_request(width, -1);
    let label = gtk::Label::new(Some(hint));
    label.add_css_class("dim-label");
    column.append(&label);
    column.append(&row);
    column
}

/// `#rrggbb` of a colour button.
pub fn rgba_hex(c: &gdk::RGBA) -> String {
    let byte = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c.red()), byte(c.green()), byte(c.blue()))
}

/// A colour button without alpha showing `color` (#rrggbb).
pub fn color_button(color: &str) -> gtk::ColorDialogButton {
    let button = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().with_alpha(false).build()));
    button.set_valign(gtk::Align::Center);
    if let Ok(rgba) = gdk::RGBA::parse(color) {
        button.set_rgba(&rgba);
    }
    button
}

/// 0..100 % slider with marks at the quarters.
pub fn brightness_scale(value: u8) -> gtk::Scale {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_value(f64::from(value));
    scale.set_digits(0);
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Right);
    scale.set_size_request(180, -1);
    for mark in [0.0, 25.0, 50.0, 75.0, 100.0] {
        scale.add_mark(mark, gtk::PositionType::Bottom, None);
    }
    scale
}

/// A choice row: `items` by name, `selected` its index (none selected for `None`).
pub fn combo_row(title: &str, subtitle: &str, items: &[String], selected: Option<usize>) -> adw::ComboRow {
    let names: Vec<&str> = items.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&names))
        .build();
    if !subtitle.is_empty() {
        row.set_subtitle(subtitle);
    }
    row.set_selected(selected.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
    row
}

/// Popover rows for a choice row whose names are long: wrapped instead of cut off, with the check mark on the
/// current choice that the default list has.
pub fn wrapping_list_factory(row: &adw::ComboRow) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let bx = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .max_width_chars(32)
            .width_chars(24)
            .hexpand(true)
            .build();
        bx.append(&label);
        bx.append(&gtk::Image::from_icon_name("object-select-symbolic"));
        item.set_child(Some(&bx));
    });
    let combo = row.downgrade();
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(bx), Some(text)) = (item.child(), item.item().and_downcast::<gtk::StringObject>()) else {
            return;
        };
        if let Some(label) = bx.first_child().and_downcast::<gtk::Label>() {
            label.set_label(&text.string());
        }
        let selected = combo.upgrade().is_some_and(|c| c.selected() == item.position());
        if let Some(mark) = bx.last_child() {
            mark.set_opacity(if selected { 1.0 } else { 0.0 });
        }
    });
    factory
}

/// A colour dot (a dashed ring for black / none: the LED is dark) for a read-only row.
pub fn swatch(color: &str) -> gtk::Picture {
    let svg = if color == "#000000" || color == "none" {
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="10" fill="none" stroke="#7a828e" stroke-width="2" stroke-dasharray="4 3"/></svg>"##.to_owned()
    } else {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="10" fill="{color}" stroke="#00000033" stroke-width="1"/></svg>"##
        )
    };
    let picture = gtk::Picture::for_paintable(&texture(&svg));
    picture.set_can_shrink(false);
    picture.set_valign(gtk::Align::Center);
    picture
}
