//! Keyboard layout: the factory layout id from one read, and whether that layout is ISO (one more key than ANSI).
//! Read-only.

use serde::Deserialize;

/// devices.json `capabilities.kb_layout`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
pub struct KbLayoutParams {
    read: String,
    /// Offset of the layout id in the reply.
    layout: usize,
    layouts: Vec<Layout>,
}

/// One known layout id.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
pub struct Layout {
    id: u8,
    name: Option<String>,
    iso: bool,
}
