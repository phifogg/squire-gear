//! Linux Bluetooth: what BlueZ already holds, via busctl (systemd). Never talks to the device itself: BlueZ reads
//! the GATT Battery Level and exposes it as `org.bluez.Battery1`; Squire only asks bluetoothd for its managed
//! objects (parsed by `squire_core::bluez`).

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::Value;

/// How long busctl may take.
pub const BUSCTL_TIMEOUT: Duration = Duration::from_secs(3);

/// BlueZ's managed objects as busctl prints them (`data[0]` of `--json=short`), or an empty object when BlueZ or
/// busctl is missing or slow. Read-only: one call to bluetoothd, nothing sent to a device.
pub fn bluez_objects(log: &dyn Fn(&str)) -> Value {
    let empty = || Value::Object(serde_json::Map::new());
    let child = Command::new("busctl")
        .args([
            "--system",
            "--json=short",
            "call",
            "org.bluez",
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => {
            log(&format!("[bluetooth] busctl failed: {e}"));
            return empty();
        }
    };
    // read both pipes on their own threads: a large answer must not fill the pipe while we wait
    let pipe = |mut p: Box<dyn Read + Send>| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = p.read_to_string(&mut text);
            let _ = tx.send(text);
        });
        rx
    };
    let stdout = pipe(Box::new(child.stdout.take().expect("piped")));
    let stderr = pipe(Box::new(child.stderr.take().expect("piped")));
    let out = match stdout.recv_timeout(BUSCTL_TIMEOUT) {
        Ok(out) => out,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            log(&format!(
                "[bluetooth] busctl failed: timed out after {} s",
                BUSCTL_TIMEOUT.as_secs()
            ));
            return empty();
        }
    };
    let status = child.wait();
    if !status.is_ok_and(|s| s.success()) {
        let err = stderr.recv_timeout(Duration::from_millis(100)).unwrap_or_default();
        log(&format!("[bluetooth] busctl: {}", err.trim()));
        return empty();
    }
    serde_json::from_str::<Value>(&out)
        .ok()
        .and_then(|v| v.get("data")?.get(0).cloned())
        .filter(Value::is_object)
        .unwrap_or_else(empty)
}
