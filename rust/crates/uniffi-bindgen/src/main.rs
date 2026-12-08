//! uniffi's binding generator as a workspace binary, so the generator always matches the uniffi version the
//! library was built with. Used by `rust/scripts/build-macos-lib.sh`.

fn main() {
    uniffi::uniffi_bindgen_main()
}
