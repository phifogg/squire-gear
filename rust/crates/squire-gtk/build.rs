//! `squire-gear --version` = the workspace version plus SQUIRE_BUILD (tools/build-id.sh; linux/build-packages.sh and
//! release.yml set it) as semver build metadata: 0.7.0+main.20261216.d377f95. Unset or empty (a release, a plain
//! `cargo build`) = the version alone.
fn main() {
    println!("cargo:rerun-if-env-changed=SQUIRE_BUILD");
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let full = match std::env::var("SQUIRE_BUILD") {
        Ok(id) if !id.trim().is_empty() => format!("{version}+{}", id.trim()),
        _ => version,
    };
    println!("cargo:rustc-env=SQUIRE_VERSION={full}");
}
