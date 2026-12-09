//! Desktop notifications: `notify-send` on Linux, `osascript` on macOS. Title and text are passed as separate
//! arguments, never put into a script, so nothing in them can run as code.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long the notifier may take before it is stopped.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Show a notification. Best effort: a missing tool or a failure is ignored (the battery output still shows).
pub fn send_notification(title: &str, message: &str) {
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
