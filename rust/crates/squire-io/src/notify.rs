//! Desktop notifications: `notify-send` on Linux, `osascript` on macOS, none yet on Windows (the tray's toasts
//! come with step 3 of docs/windows.md). Title and text are passed as separate arguments, never put into a script,
//! so nothing in them can run as code.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long the notifier may take before it is stopped.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Show a notification. Best effort: a missing tool or a failure is ignored (the battery output still shows).
pub fn send_notification(title: &str, message: &str) {
    if cfg!(windows) {
        return; // no tool to call; the low-battery state is still kept, so nothing repeats once toasts exist
    }
    let mut command = if cfg!(target_os = "macos") {
        let mut c = Command::new("osascript");
        c.args([
            "-e",
            "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run",
            title,
            message,
        ]);
        c
    } else {
        let mut c = Command::new("notify-send");
        c.args(["--app-name=Squire", "--icon=squire-gear", "--", title, message]);
        c
    };
    let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    // bounded like every other wait: a hanging notifier must not hold the battery output
    let start = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if start.elapsed() >= TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The low-battery rule on one poll's results, with its state in the state folder: notifies each device once when
/// it falls to its own warning level (reset by charging or recovering). Returns the devices notified. The CLI's
/// `--notify`; the Linux tray takes `low_battery` and shows the notices itself.
pub fn notify_low_battery(results: &[squire_core::battery::Battery]) -> Vec<String> {
    low_battery(results)
        .into_iter()
        .map(|notice| {
            send_notification(&notice.title, &notice.body);
            notice.device
        })
        .collect()
}

/// The low-battery rule alone: the notices due on this poll, with notified.json updated as if they were shown.
pub fn low_battery(results: &[squire_core::battery::Battery]) -> Vec<squire_core::battery::Notice> {
    use squire_core::battery::{check_low_battery, Notified};

    use crate::state::{read_state_file, write_state_file, NOTIFIED};

    let mut state: Notified = read_state_file(NOTIFIED)
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let before = state.clone();
    let notices = check_low_battery(results, &mut state);
    if state != before {
        // spelled as the Python apps wrote it: {"model": true, ...}
        let entries: Vec<String> = state
            .iter()
            .map(|(device, flag)| format!("{}: {flag}", serde_json::Value::String(device.clone())))
            .collect();
        let _ = write_state_file(NOTIFIED, &format!("{{{}}}", entries.join(", ")));
    }
    notices
}
