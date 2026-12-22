//! The window (WinUI 3 through windows-reactor), laid out like the Linux and Mac ones: devices on the left, the
//! selected device drawn in the middle with clickable zones, the zone's values on the right. One component holds the
//! state and describes the whole window after every message; reads run on a worker thread. It only reads: nothing here
//! calls `core::write`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use squire_core::battery::Battery;
use squire_core::settings::{KeyboardSettings, MouseSettings, Settings};
use squire_ui::core::{self, status_of, Model, Reading};
use squire_ui::drawings::{self, keyboard as kb_drawing, mouse as mouse_drawing};
use squire_ui::pages::keyboard::KeyboardPage;
use squire_ui::pages::mouse::MousePage;
use squire_ui::pages::{self, keyboard_logic, mouse_logic, Page};
use windows_reactor::*;

use crate::options::Options;
use crate::picture;
use crate::rows::{self, Row};
use crate::win;

/// The window's title; a second start finds the open window by it.
pub const TITLE: &str = "Squire Settings";
/// Until the editors come: the banner of a device whose settings were read.
const READ_ONLY: &str = "Shown only: this version of the window cannot change settings yet.";
/// The right column's width.
const INSPECTOR_W: f64 = 360.0;
/// A card's height (title and one line).
const CARD_H: f64 = 54.0;
/// The drawings' pixels per unit: sharp up to 200 % display scaling.
const DRAWING_SCALE: f32 = 2.0;
/// Segoe Fluent Icons / Segoe MDL2 Assets, both part of Windows.
const ICON_KEYBOARD: &str = "\u{E92E}";
const ICON_MOUSE: &str = "\u{E962}";
const ICON_REFRESH: &str = "\u{E72C}";

/// Open the window; returns when it is closed. An error is Windows' code and its text.
pub fn run(options: Options) -> Result<(), (i32, String)> {
    App::run_component::<SettingsWindow>(options).map_err(|e| (e.code().0, e.to_string()))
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
    /// Ask for the native window (again, until it is there).
    Opening,
    /// The native window exists.
    Opened(isize),
    /// `--screenshot`: take it now.
    Capture,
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
    /// The last drawing: its SVG and the picture, so an unchanged one is not drawn again.
    drawing: RefCell<Option<(String, EncodedImage)>>,
}

impl SettingsWindow {
    fn refresh(&mut self, cx: &ComponentContext<Self>) {
        if self.loading {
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
        if !listed.iter().any(|m| Some(&m.id) == self.device.as_ref()) {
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

    /// `--screenshot PATH ZONE`: the page and card of `zone`.
    fn show_zone(&mut self, zone: &str) {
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
                    }
                    // time to lay out, load the picture and finish WinUI's entrance animations
                    self.capturing = Some(cx.set_timeout(Duration::from_millis(1200), Message::Capture));
                }
            }
            Message::Device(id) => self.device = Some(id),
            Message::Zone(zone) => self.select_zone(&zone),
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
        NavigationView::new()
            .pane_display_mode(NavigationViewPaneDisplayMode::Left)
            .open_pane_length(260.0)
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .is_pane_toggle_button_visible(false)
            .is_settings_visible(false)
            .pane_title("Devices")
            .keyed_menu_items(self.sidebar())
            .pane_footer(
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .on_click(cx.message(Message::Refresh))
                    .content(icon_text(ICON_REFRESH, "Read devices again"))
                    .automation_name("Read devices again")
                    .is_enabled(!self.loading)
                    .margin(8.0),
            )
            .on_selected_tag_changed(cx.callback(|tag: Option<std::rc::Rc<str>>| {
                Message::Device(tag.map(|t| t.to_string()).unwrap_or_default())
            }))
            .content(self.content(cx))
            .into()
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
                    .icon(Icon::font(if m.kind == "keyboard" {
                        ICON_KEYBOARD
                    } else {
                        ICON_MOUSE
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
        let (stage, inspector) = match (page, settings) {
            (Page::Mouse(p), Some(Settings::Mouse(s))) => (
                self.mouse_stage(cx, device, p, s, battery),
                mouse_inspector(p, s, battery),
            ),
            (Page::Keyboard(p), Some(Settings::Keyboard(k))) => (
                self.keyboard_stage(cx, device, p, k, battery),
                keyboard_inspector(p, k, battery),
            ),
            _ => return status("Not read", "", false),
        };
        let body = Grid::new()
            .columns([GridLength::STAR, GridLength::Pixel(INSPECTOR_W)])
            .children((
                ScrollViewer::new()
                    .horizontal_scroll_bar_visibility(ScrollBarVisibility::Auto)
                    .content(stage)
                    .grid_column(0),
                ScrollViewer::new()
                    .content(inspector)
                    .automation_name("Values")
                    .grid_column(1),
            ));
        with_banner(READ_ONLY, body.into())
    }

    fn mouse_stage(
        &self,
        cx: &ViewContext<Self>,
        device: &str,
        page: &MousePage,
        s: &MouseSettings,
        battery: Option<&Battery>,
    ) -> View {
        let card = |zone: &str, title: &str, width: f64| {
            let value = mouse_logic::zone_summary(&page.caps, s, zone);
            card(cx, zone, title, &value, width, page.selected == zone)
        };
        if self.options.plain || !drawings::has_drawing(device) {
            let zones = page.caps.page_zones();
            return plain_stage(&s.name, battery, zones.iter().map(|(z, t)| card(z, t, 190.0)).collect());
        }
        let mut stage = Stage::new(&s.name, battery);
        let (x, y, w, h) = mouse_drawing::DRAWING;
        if let Some(image) = self.picture(mouse_drawing::mouse_svg(s)) {
            stage.picture(image, "Top view of the mouse with its three light zones", x, y, w, h);
        }
        for (zone, x, y, w) in mouse_drawing::LINES {
            stage.line(zone == page.selected, f64::from(x), f64::from(y), f64::from(w), 1.0);
        }
        for (zone, x, y, w, h) in mouse_drawing::HOTSPOTS {
            let (x, y, w, h) = (f64::from(x), f64::from(y), f64::from(w), f64::from(h));
            let title = mouse_logic::zone_title(zone);
            stage.hotspot(cx, zone, &title, zone == page.selected, (x, y, w, h));
        }
        for (zone, x, y) in mouse_drawing::CALLOUTS {
            stage.put(
                card(zone, &mouse_logic::card_title(zone), 150.0),
                f64::from(x),
                f64::from(y),
            );
        }
        let chips = mouse_drawing::CHIPS
            .iter()
            .map(|z| card(z, &mouse_logic::card_title(z), 190.0));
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
        let light = page.known.as_ref();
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
        let (x, y) = ((mouse_drawing::STAGE_W - kb_drawing::KB_W) / 2, 230);
        if let Some(image) = self.picture(kb_drawing::keyboard_svg(&page.caps, k, light, None)) {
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
            stage.hotspot(cx, "kb_light", "Lighting", selected, area);
            stage.line(selected, middle, y - 22.0, 1.0, 36.0);
            stage.put(card("kb_light", 170.0), middle - 85.0, y - 76.0);
        }
        let chips = zones.iter().filter(|z| **z != "kb_light").map(|z| card(z, 190.0));
        stage.chips("Click the keys, or one of these:", chips.collect());
        stage.into()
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

fn mouse_inspector(page: &MousePage, s: &MouseSettings, battery: Option<&Battery>) -> View {
    let zone = page.selected.as_str();
    inspector(
        &mouse_logic::zone_title(zone),
        mouse_logic::zone_kind(zone),
        &rows::mouse_zone(&page.caps, s, zone, battery),
        &mouse_logic::device_rows(s)
            .into_iter()
            .map(Row::from)
            .collect::<Vec<_>>(),
    )
}

fn keyboard_inspector(page: &KeyboardPage, k: &KeyboardSettings, battery: Option<&Battery>) -> View {
    let zone = page.selected.as_str();
    let device: Vec<Row> = keyboard_logic::device_rows(k)
        .into_iter()
        .map(|(title, value)| Row::from((title, value, String::new())))
        .collect();
    inspector(
        keyboard_logic::zone_title(zone),
        rows::keyboard_note(zone, page.known.is_some()),
        &rows::keyboard_zone(k, zone, page.known.as_ref(), battery),
        &device,
    )
}

/// The right column: the selected zone's values, then the device's facts.
fn inspector(title: &str, note: &str, zone: &[Row], device: &[Row]) -> View {
    StackPanel::new()
        .spacing(4.0)
        .children((
            heading(title),
            small(note).margin(Thickness::new(0.0, 0.0, 0.0, 6.0)),
            group(zone),
            heading("Device").margin(Thickness::new(0.0, 18.0, 0.0, 4.0)),
            group(device),
        ))
        .margin(Thickness::new(4.0, 20.0, 20.0, 20.0))
        .into()
}

fn group(rows: &[Row]) -> View {
    let lines: Vec<View> = rows.iter().map(row_view).collect();
    StackPanel::new().spacing(3.0).children(lines).into()
}

fn row_view(r: &Row) -> View {
    let mut left: Vec<View> = vec![TextBlock::new().text(&r.title).text_wrapping(TextWrapping::Wrap).into()];
    if !r.note.is_empty() {
        left.push(small(&r.note).into());
    }
    let mut right: Vec<View> = Vec::new();
    if !r.value.is_empty() {
        right.push(
            TextBlock::new()
                .text(&r.value)
                .text_wrapping(TextWrapping::Wrap)
                .max_width(170.0)
                .into(),
        );
    }
    if let Some(color) = r.color.as_deref().and_then(parse_color) {
        right.push(
            Border::new()
                .background(color)
                .border_brush(ThemeBrush::CardStroke)
                .border_thickness(1.0)
                .corner_radius(4.0)
                .content("")
                .automation_name(r.color.as_deref().unwrap_or_default())
                .width(36.0)
                .height(20.0)
                .into(),
        );
    }
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(4.0)
        .padding(Thickness::xy(14.0, 10.0))
        .content(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(12.0)
                .children((
                    StackPanel::new()
                        .children(left)
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(0),
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(10.0)
                        .children(right)
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(1),
                )),
        )
        .min_height(46.0)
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
    Grid::new()
        .rows([GridLength::Auto, GridLength::STAR])
        .children((
            InfoBar::new()
                .is_open(true)
                .is_closable(false)
                .severity(InfoBarSeverity::Informational)
                .message(text)
                .margin(Thickness::new(20.0, 16.0, 20.0, 0.0))
                .grid_row(0),
            Border::new().content(content).grid_row(1),
        ))
        .into()
}

fn heading(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_size(16.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .text_wrapping(TextWrapping::Wrap)
}

/// Secondary text.
fn small(text: &str) -> TextBlock {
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

/// `#rrggbb`.
fn parse_color(hex: &str) -> Option<Color> {
    let v = u32::from_str_radix(hex.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some(Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}
