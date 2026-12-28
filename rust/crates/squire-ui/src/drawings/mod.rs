//! Drawings per model id (own neutral artwork, no ASUS marks) and the stage layout around them. A model without a
//! drawing gets the plain stage (one card per setting), so a new device is usable before a drawing exists.

pub mod gamepad;
pub mod keyboard;
pub mod mouse;

/// Whether `model` (devices.json id) has a drawing.
pub fn has_drawing(model: &str) -> bool {
    model == "falchion-rx-lp" || mouse::layout(model).is_some() || gamepad::svg(model).is_some()
}
