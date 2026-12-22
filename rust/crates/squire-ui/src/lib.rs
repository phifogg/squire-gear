//! The settings window without its toolkit, shared by the Linux window (squire-gtk) and the Windows one: the reads,
//! Apply and Show bytes over the core ([`core`]), what each page holds pending and says ([`pages`]), and the device
//! drawings as SVG with their stage layout ([`drawings`]). No GTK, no WinUI: tested on every system.

pub mod core;
pub mod drawings;
pub mod pages;
