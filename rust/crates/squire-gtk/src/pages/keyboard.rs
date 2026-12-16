//! The keyboard page. Step 3 of phase 9 ports it; until then the window shows a placeholder for it.

/// The keyboard page's state.
#[allow(dead_code)] // read once step 3 ports the keyboard page
pub struct KeyboardPage {
    /// devices.json id.
    pub id: String,
}

impl KeyboardPage {
    /// The page of keyboard model `id`.
    pub fn new(id: &str) -> Self {
        Self { id: id.into() }
    }
}
