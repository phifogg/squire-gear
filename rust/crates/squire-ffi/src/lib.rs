//! Swift bindings for the Mac app, generated with uniffi.
//!
//! The Swift side (`squire_ffi.swift` plus a C header and module map) is generated from this crate by
//! `rust/scripts/build-macos-lib.sh`; nothing here is written by hand on the Swift side.
//! For now the crate exports a single function, enough to show the build chain from Cargo to Squire.app works.

uniffi::setup_scaffolding!();

/// The product version this library was built from, e.g. `0.7.0-alpha`.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exported version is the workspace's product version, not a separate number.
    #[test]
    fn core_version_is_the_workspace_version() {
        assert_eq!(core_version(), env!("CARGO_PKG_VERSION"));
        assert!(!core_version().is_empty());
    }
}
