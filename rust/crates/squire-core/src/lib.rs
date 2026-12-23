//! Squire core: the device models and protocol logic, without I/O (see docs/rust-core.md).
//!
//! Layers, bottom up: `registry` (devices.json), `protocol` (framing, echo search, the error reply), `routes` (how
//! each device is reached), `capabilities` (one module per capability: byte check, builders, reply parser and the
//! read-back check of an edit, filling `settings`) and `allowlist` (the gate every packet goes through). Beside
//! them: `battery` (readings, the low-battery rule), `bluez`, `firmware` (update check without the request),
//! `presets` and `lighting_memory` (Squire's own files, as text) and `text` (how values are spelled in messages).
#![warn(missing_docs)]

pub mod acceptance;
pub mod allowlist;
pub mod api;
pub mod battery;
pub mod bluez;
pub mod capabilities;
pub mod edit;
pub mod firmware;
pub mod hex;
pub mod lighting_memory;
pub mod options;
pub mod presets;
pub mod protocol;
pub mod receiver;
pub mod registry;
pub mod report;
pub mod routes;
pub mod session;
pub mod settings;
#[cfg(feature = "testing")]
pub mod testing;
pub mod text;
pub mod transport;
pub mod tray;
