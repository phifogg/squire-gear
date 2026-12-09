//! Keyboard layout: the factory layout id from one read, and whether that layout is ISO (one more key than ANSI).
//! Read-only.

use serde::Deserialize;

use super::Capability;
use crate::settings::Settings;

/// devices.json `capabilities.kb_layout`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KbLayoutParams {
    read: String,
    /// Offset of the layout id in the reply.
    layout: usize,
    layouts: Vec<Layout>,
}

/// One known layout id.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    id: u8,
    name: Option<String>,
    iso: bool,
}

/// The layout read of one keyboard model.
pub struct KbLayout {
    params: KbLayoutParams,
}

impl KbLayout {
    /// Builds the capability from its parameters.
    pub fn new(params: &KbLayoutParams) -> Self {
        KbLayout { params: params.clone() }
    }
}

impl Capability for KbLayout {
    fn name(&self) -> &'static str {
        "kb_layout"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &[]
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let Settings::Keyboard(k) = s else { return };
        if read != self.params.read {
            return;
        }
        let id = p[self.params.layout];
        k.layout_id = Some(id);
        k.layout = self
            .params
            .layouts
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| l.name.clone());
        k.iso = Some(self.params.layouts.iter().any(|l| l.id == id && l.iso));
    }
}
