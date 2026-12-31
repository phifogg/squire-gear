//! The repository's packaging checks (test_devices.py, test_squire_tray.py's PackagingTests and test_version.py's
//! build id tests until phase 9): linux/packaging/nfpm.yaml against the repository and the paths the binary
//! expects, both installers, and that every build says which build it is. Reads files only; nfpm.yaml is read line
//! by line (its `contents` list has one `- src:` item per file), so no YAML crate is needed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// One file of the package: `src`, `dst`, `packager` (deb / rpm only) and `mode`.
#[derive(Debug, Default, Clone)]
struct Item {
    src: String,
    dst: String,
    packager: Option<String>,
    mode: Option<String>,
}

/// nfpm.yaml's `contents`, keyed by (dst, packager).
fn contents() -> HashMap<(String, Option<String>), Item> {
    let text = read("linux/packaging/nfpm.yaml");
    let mut items: Vec<Item> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with("contents:") {
            inside = true;
            continue;
        }
        if inside && !line.is_empty() && !line.starts_with(' ') && !line.starts_with('#') {
            break; // the next top-level key
        }
        if !inside {
            continue;
        }
        let line = line.trim();
        if let Some(src) = line.strip_prefix("- src:") {
            items.push(Item {
                src: src.trim().into(),
                ..Default::default()
            });
        } else if let Some(item) = items.last_mut() {
            if let Some(v) = line.strip_prefix("dst:") {
                item.dst = v.trim().into();
            } else if let Some(v) = line.strip_prefix("packager:") {
                item.packager = Some(v.trim().into());
            } else if let Some(v) = line.strip_prefix("file_info: {mode:") {
                item.mode = Some(v.trim_end_matches('}').trim().into());
            }
        }
    }
    assert!(items.len() > 5, "nfpm.yaml's contents not found");
    items
        .into_iter()
        .map(|i| ((i.dst.clone(), i.packager.clone()), i))
        .collect()
}

fn item(dst: &str) -> Item {
    contents()
        .remove(&(dst.to_owned(), None))
        .unwrap_or_else(|| panic!("nfpm.yaml has no {dst}"))
}

/// The value of a top-level `key: value` line of nfpm.yaml.
fn nfpm_value(key: &str) -> String {
    read("linux/packaging/nfpm.yaml")
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key}:")))
        .map(|v| v.split('#').next().unwrap_or("").trim().to_owned())
        .unwrap_or_default()
}

/// The text of the first `<tag>` in `xml` (no attributes on these tags).
fn xml_text<'a>(xml: &'a str, tag: &str) -> &'a str {
    let open = format!("<{tag}>");
    let start = xml.find(&open).unwrap_or_else(|| panic!("no <{tag}>")) + open.len();
    let end = start + xml[start..].find(&format!("</{tag}>")).expect("closed");
    &xml[start..end]
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Written by linux/build-packages.sh before nfpm runs: the binary for the package's architecture.
const BUILT: &str = "rust/target/package/squire";

#[test]
fn every_source_exists() {
    for item in contents().values() {
        if item.src != BUILT {
            assert!(root().join(&item.src).is_file(), "{} is missing", item.src);
        }
    }
    for script in ["linux/packaging/postinstall.sh", "linux/packaging/postremove.sh"] {
        assert!(read("linux/packaging/nfpm.yaml").contains(script));
        assert!(root().join(script).is_file());
    }
}

#[test]
fn packages_carry_one_binary_and_no_python() {
    let squire = item("/usr/bin/squire");
    assert_eq!((squire.src.as_str(), squire.mode.as_deref()), (BUILT, Some("0755")));
    assert_eq!(nfpm_value("arch"), "${ARCH}");
    let script = read("linux/build-packages.sh");
    assert!(script.contains(BUILT));
    assert!(script.contains("-p squire-cli --features gui"));
    for item in contents().values() {
        assert!(
            !item.src.ends_with(".py") && !item.src.ends_with(".so") && !item.src.ends_with(".json"),
            "{}",
            item.src
        );
    }
    assert!(!read("linux/packaging/nfpm.yaml").contains("python3"));
}

#[test]
fn tray_icon_is_where_the_binary_looks() {
    // squire-gtk's icon_dir(): /usr/share/squire-gear/icons for a binary under /usr
    let icon = item("/usr/share/squire-gear/icons/squire-gear-symbolic.svg");
    assert_eq!(icon.src, "linux/icons/squire-gear-symbolic.svg");
    assert!(read("rust/crates/squire-gtk/src/lib.rs").contains("\"/usr/share/squire-gear/icons\""));
}

#[test]
fn one_desktop_entry_starts_tray_and_window() {
    let entry = "/usr/share/applications/io.github.phifogg.Squire.desktop";
    assert!(read(&item(entry).src).contains("\nExec=squire --app\n"));
    let apps: Vec<String> = contents()
        .into_keys()
        .map(|(dst, _)| dst)
        .filter(|d| d.starts_with("/usr/share/applications/"))
        .collect();
    assert_eq!(apps, [entry]);
    // 0.9's autostart entry runs /usr/bin/squire-tray: a wrapper for 0.10 only
    let wrapper = item("/usr/bin/squire-tray");
    assert_eq!(wrapper.mode.as_deref(), Some("0755"));
    assert!(read(&wrapper.src).contains("exec /usr/bin/squire --tray \"$@\""));
}

#[test]
fn udev_rule_is_the_file_install_sh_uses() {
    assert_eq!(
        item("/usr/lib/udev/rules.d/70-squire-gear.rules").src,
        "linux/70-squire-gear.rules"
    );
    assert!(read("linux/install.sh").contains("70-squire-gear.rules"));
}

#[test]
fn metainfo_is_installed_and_names_the_package() {
    let src = "linux/packaging/io.github.phifogg.Squire.metainfo.xml";
    assert_eq!(
        item("/usr/share/metainfo/io.github.phifogg.Squire.metainfo.xml").src,
        src
    );
    assert!(read("linux/install.sh").contains("packaging/io.github.phifogg.Squire.metainfo.xml"));
    let xml = read(src);
    assert_eq!(xml_text(&xml, "project_license"), "MIT");
    assert_eq!(xml_text(&xml, "pkgname"), nfpm_value("name")); // App Center links the package by it
    assert!(xml.contains("<launchable type=\"desktop-id\">io.github.phifogg.Squire.desktop</launchable>"));
}

#[test]
fn package_description_is_the_metainfo_text() {
    // App Center shows the .deb's description before install: the same text as the metainfo
    let xml = read("linux/packaging/io.github.phifogg.Squire.metainfo.xml");
    let nfpm = read("linux/packaging/nfpm.yaml");
    let start = nfpm.find("description: |\n").expect("a description") + "description: |\n".len();
    let block: Vec<&str> = nfpm[start..]
        .lines()
        .take_while(|l| l.is_empty() || l.starts_with("  "))
        .collect();
    let (summary, rest) = block.split_first().expect("a summary line");
    assert_eq!(summary.trim(), xml_text(&xml, "summary"));
    let paragraphs: Vec<String> = rest
        .join("\n")
        .split("\n\n")
        .map(words)
        .filter(|p| !p.is_empty())
        .collect();
    let description = xml_text(&xml, "description");
    let expected: Vec<String> = description
        .split("<p>")
        .skip(1)
        .map(|p| words(p.split("</p>").next().unwrap_or("")))
        .collect();
    assert_eq!(paragraphs, expected);
}

#[test]
fn deb_and_rpm_need_gtk4_and_libadwaita_1_4() {
    let nfpm = read("linux/packaging/nfpm.yaml");
    for packager in ["deb:", "rpm:"] {
        let start = nfpm.find(&format!("  {packager}\n")).expect(packager);
        let section: String = nfpm[start..]
            .lines()
            .skip(1)
            .take_while(|l| l.starts_with("    "))
            .collect::<Vec<_>>()
            .join("\n");
        let depends = section.split("recommends:").next().unwrap_or("");
        assert!(depends.contains("gtk"), "{packager} {depends}");
        assert!(
            depends.contains("libadwaita-1-0 (>= 1.4)") || depends.contains("libadwaita >= 1.4"),
            "{packager} {depends}"
        );
    }
}

#[test]
fn linux_installer_builds_the_one_binary_and_needs_cargo() {
    // without cargo it stops before installing anything and points to the packages
    let text = read("linux/install.sh");
    assert!(text.contains("cargo build --locked --release -q -p squire-cli --features gui"));
    assert!(text.contains("install -m 0755 \"$REPO/rust/target/release/squire\" \"$BIN_DIR/squire\""));
    assert!(text.find("if ! command -v cargo") < text.find("mkdir -p \"$BIN_DIR\""));
}

#[test]
fn swiftbar_plugin_runs_the_rust_cli() {
    // macOS install.sh: the plugin runs the app's CLI or one built from the checkout
    let text = read("install.sh");
    assert!(text.contains("exec \"\\$CLI\" --swiftbar --notify"));
    assert!(text.contains("Contents/Helpers/squire"));
    assert!(text.contains("rust/scripts/build-macos-cli.sh"));
}

#[test]
fn every_build_says_which_build_it_is() {
    // the packages (version, binary), both installers and the release workflow's binary (owner, 2026-12-16)
    let packages = read("linux/build-packages.sh");
    for needle in [
        "tools/build-id.sh",
        "SQUIRE_BUILD=\"$BUILD_ID\"",
        "VERSION=\"$VERSION+$BUILD_ID\"",
    ] {
        assert!(packages.contains(needle), "{needle}");
    }
    let linux = read("linux/install.sh");
    for needle in [
        "BUILD_ID=\"$(\"$REPO/tools/build-id.sh\")\"",
        "SQUIRE_BUILD=\"$BUILD_ID\" cargo build",
    ] {
        assert!(linux.contains(needle), "{needle}");
    }
    assert!(read("install.sh")
        .contains("SQUIRE_BUILD=\"$(\"$HERE/tools/build-id.sh\")\" \"$HERE/rust/scripts/build-macos-cli.sh\""));
    assert!(read(".github/workflows/release.yml").contains("SQUIRE_BUILD: ${{ needs.version.outputs.suffix }}"));
    for build in [
        "rust/crates/squire-cli/build.rs",
        "rust/crates/squire-gtk/build.rs",
        "rust/crates/squire-win/build.rs",
        "rust/crates/squire-winui/build.rs",
    ] {
        assert!(read(build).contains("env::var(\"SQUIRE_BUILD\")"), "{build}");
    }
    assert!(read("rust/crates/squire-cli/src/main.rs").contains("version = env!(\"SQUIRE_VERSION\")"));
    assert!(read("rust/crates/squire-win/src/app.rs").contains("env!(\"SQUIRE_VERSION\")"));
    let zip = read("windows/build-zip.ps1");
    for needle in [
        "Test-Path Env:BUILD_SUFFIX",
        "tools/build-id.sh",
        "$env:SQUIRE_BUILD = $BuildId",
    ] {
        assert!(zip.contains(needle), "{needle}");
    }
}

#[test]
fn windows_zip_carries_the_three_exes_and_is_released() {
    let zip = read("windows/build-zip.ps1");
    for needle in [
        "-p squire-cli -p squire-win -p squire-winui",
        "'squire.exe'",
        "'squire-tray.exe'",
        "'squire-settings.exe'",
        "'LICENSE'",
        "'README.txt'",
        "-windows-x64.zip",
    ] {
        assert!(zip.contains(needle), "{needle}");
    }
    assert!(root().join("windows/README.txt").is_file());
    let release = read(".github/workflows/release.yml");
    for needle in [
        "./windows/build-installer.ps1",
        "./windows/test-installer.ps1",
        "\"Squire-$v-windows-x64.zip\"",
        "\"Squire-$v-windows-x64-setup.exe\"",
        "-eq 14",
        "> SHA256SUMS",
        "-eq 8",
    ] {
        assert!(release.contains(needle), "{needle}");
    }
}

#[test]
fn windows_installer_carries_the_zips_files() {
    let setup = read("windows/setup.iss");
    for file in [
        "squire.exe",
        "squire-tray.exe",
        "squire-settings.exe",
        "LICENSE.txt",
        "README.txt",
    ] {
        assert!(setup.contains(&format!("Source: \"{{#Source}}\\{file}\"")), "{file}");
    }
    // per user, and the names it shares with the programs
    assert!(setup.contains("PrivilegesRequired=lowest"));
    let window = read("rust/crates/squire-winui/src/win.rs");
    assert!(window.contains("Local\\\\io.github.phifogg.Squire.settings"));
    assert!(setup.contains("AppMutex=Local\\io.github.phifogg.Squire.settings"));
    let tray = read("rust/crates/squire-win/src/win.rs");
    assert!(tray.contains("RUN_VALUE: &str = \"Squire\"") && setup.contains("ValueName: \"Squire\""));
    assert!(read("rust/crates/squire-win/src/main.rs").contains("\"--quit\""));
    // the runtime version belongs to this windows-reactor (its RUNTIME_VERSION): look at both on an update
    assert!(read("rust/crates/squire-winui/Cargo.toml").contains("=0.101"));
    for needle in ["RuntimeMajor 2", "RuntimeMinor 6", "RuntimeBuild 4"] {
        assert!(setup.contains(needle), "{needle}");
    }
    // the same programs as the zip: built once, by build-zip.ps1
    assert!(read("windows/build-installer.ps1").contains("'build-zip.ps1'"));
}

#[test]
fn build_id_of_this_checkout() {
    // <branch>.<YYYYMMDD>.<sha7>[.dirty], or nothing at a clean release tag, or "nogit" outside a checkout
    let out = Command::new("sh")
        .arg(root().join("tools/build-id.sh"))
        .output()
        .expect("sh runs");
    assert!(out.status.success());
    let id = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if id.is_empty() || id == "nogit" {
        return;
    }
    let parts: Vec<&str> = id.split('.').collect();
    assert!(matches!(parts.len(), 3 | 4), "{id}");
    assert!(
        !parts[0].is_empty() && parts[0].chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "{id}"
    );
    assert!(
        parts[1].len() == 8 && parts[1].chars().all(|c| c.is_ascii_digit()),
        "{id}"
    );
    assert!(
        parts[2].len() == 7 && parts[2].chars().all(|c| c.is_ascii_hexdigit()),
        "{id}"
    );
    assert!(parts.len() == 3 || parts[3] == "dirty", "{id}");
}

/// README's Devices section follows devices.json: one row per tested model in its first table, and every untested
/// model (`Device::untested_by`), by its name, in the second (a report that confirms a model moves its row).
#[test]
fn readme_lists_every_model_by_status() {
    let readme = read("README.md");
    let section = readme
        .split("\n## Devices\n")
        .nth(1)
        .and_then(|s| s.split("\n## ").next())
        .expect("README has a Devices section");
    let tables: Vec<Vec<String>> = section
        .split("\n\n")
        .filter(|block| block.starts_with("| Device |"))
        .map(|table| {
            table
                .lines()
                .skip(2)
                .filter_map(|row| row.split('|').nth(1).map(|cell| cell.trim().to_owned()))
                .collect()
        })
        .collect();
    assert_eq!(tables.len(), 2, "a tested and an untested table");
    let registry = squire_core::registry::Registry::bundled().unwrap();
    let (untested, tested): (Vec<_>, Vec<_>) = registry.devices().iter().partition(|d| d.untested_by().is_some());
    assert_eq!(tables[0].len(), tested.len(), "tested rows: {:?}", tables[0]);
    let names: Vec<String> = untested.iter().map(|d| d.name().to_owned()).collect();
    assert_eq!(tables[1], names, "untested rows in devices.json's order");
}

/// Every cable and dongle route in devices.json (tested or untested): a udev line for its pid and interface, so it
/// works without root, and a modalias in the metainfo, so App Center offers Squire for that device.
#[test]
fn every_cable_route_has_a_udev_rule_and_a_modalias() {
    let devices: serde_json::Value = serde_json::from_str(&read("devices.json")).expect("devices.json");
    let rules = read("linux/70-squire-gear.rules");
    let metainfo = read("linux/packaging/io.github.phifogg.Squire.metainfo.xml");
    let mut checked = 0;
    for model in devices["devices"].as_array().expect("devices") {
        for route in model["routes"].as_array().expect("routes") {
            if route["connection"] != "wired" && route["connection"] != "dongle" {
                continue;
            }
            // a dongle with report IDs is a receiver of the model's own: its pid and interface are the receiver's
            let at = match route["receiver"].as_str() {
                Some(id) => devices["receivers"]
                    .as_array()
                    .expect("receivers")
                    .iter()
                    .find(|r| r["id"] == id)
                    .expect("receiver"),
                None => route,
            };
            let pid = at["pid"].as_str().expect("pid");
            let interface = at["interface"].as_u64().expect("interface");
            let rule = format!(
                "ENV{{ID_MODEL_ID}}==\"{pid}\", ENV{{ID_USB_INTERFACE_NUM}}==\"{interface:02}\", TAG+=\"uaccess\""
            );
            assert!(
                rules.contains(&rule),
                "70-squire-gear.rules lacks {pid} interface {interface}"
            );
            let alias = format!("<modalias>usb:v0B05p{}*</modalias>", pid.to_uppercase());
            assert!(metainfo.contains(&alias), "metainfo lacks {alias}");
            checked += 1;
        }
    }
    assert_eq!(checked, 27, "cable and dongle routes in devices.json");
}
