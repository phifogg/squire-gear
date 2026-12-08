//! Squire core: the device models and protocol logic, without I/O (see docs/rust-core.md).
//!
//! Layers, bottom up: `registry` (devices.json), `protocol` (framing, echo search, the error reply), `routes` (how
//! each device is reached), `capabilities` (one module per capability: the byte check of its writes, and where
//! ported its builders and parsers) and `allowlist` (the gate every packet goes through).
#![warn(missing_docs)]

pub mod allowlist;
pub mod capabilities;
pub mod hex;
pub mod protocol;
pub mod registry;
pub mod routes;
