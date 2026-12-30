//! The device pages' widgets; their state, logic and wording are squire-ui's, shared with the Windows window.

pub mod keyboard;
pub mod mouse;

pub use squire_ui::pages::keyboard::KeyboardPage;
pub use squire_ui::pages::mouse::MousePage;
pub use squire_ui::pages::{board, firmware, keyboard_logic, mouse_logic, pad_logic, vib_logic, Page, Work};
