//! What both backends share: the targets, packet framing, reply interpretation, the device lock and the read
//! loop with its statistics.

use std::fs::OpenOptions;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a query waits for its echo before the device counts as not answering.
pub const TIMEOUT: Duration = Duration::from_millis(1000);
/// Collections on a usage page from here up are vendor-defined; only those are ever opened.
pub const MIN_VENDOR_PAGE: u32 = 0xff00;
pub const VENDOR_ID: u16 = 0x0b05;

/// One way to reach one device and the read that returns its battery.
pub struct Target {
    pub device: &'static str,
    pub route: &'static str,
    pub pid: u16,
    /// The USB interface of the vendor collections (Omni 2, keyboard cable 1, mouse cable 0). Used on Windows,
    /// where every top-level collection has a path of its own: only collections of this interface are opened.
    pub interface: i32,
    /// None: unnumbered reports (cable).
    pub report_id: Option<u8>,
    pub command: [u8; 2],
    /// Offsets into the reply, counted from the echoed command.
    pub percent_at: usize,
    pub charging_at: usize,
}

/// Per device in priority order: cable before receiver.
pub const TARGETS: [Target; 4] = [
    Target {
        device: "keyboard",
        route: "cable",
        pid: 0x1b04,
        interface: 1,
        report_id: None,
        command: [0x12, 0x01],
        percent_at: 5,
        charging_at: 8,
    },
    Target {
        device: "keyboard",
        route: "omni",
        pid: 0x1ace,
        interface: 2,
        report_id: Some(0x02),
        command: [0x12, 0x01],
        percent_at: 5,
        charging_at: 8,
    },
    Target {
        device: "mouse",
        route: "cable",
        pid: 0x1c0c,
        interface: 0,
        report_id: None,
        command: [0x12, 0x07],
        percent_at: 4,
        charging_at: 9,
    },
    Target {
        device: "mouse",
        route: "omni",
        pid: 0x1ace,
        interface: 2,
        report_id: Some(0x03),
        command: [0x12, 0x07],
        percent_at: 4,
        charging_at: 9,
    },
];

impl Target {
    /// The packet as hidapi takes it: report ID first (0 for unnumbered), padded to the device's report length
    /// plus that byte (cable 65, receiver 64).
    pub fn packet(&self) -> Vec<u8> {
        let mut p = match self.report_id {
            Some(id) => {
                let mut p = vec![0u8; 64];
                p[0] = id;
                p
            }
            None => vec![0u8; 65],
        };
        p[1..3].copy_from_slice(&self.command);
        p
    }

    fn offset(&self) -> usize {
        usize::from(self.report_id.is_some())
    }

    /// True once a reply echoes the command: the query can stop waiting.
    pub fn echoed(&self, replies: &[Vec<u8>]) -> bool {
        replies.iter().any(|r| self.is_echo(r))
    }

    fn is_echo(&self, r: &[u8]) -> bool {
        let o = self.offset();
        let id_ok = self.report_id.is_none_or(|id| r.first() == Some(&id));
        id_ok && r.get(o..o + 2) == Some(&self.command[..])
    }

    /// `ff aa` only counts when no echo arrives: the receiver sometimes sends it before the real reply.
    pub fn interpret(&self, replies: &[Vec<u8>]) -> Reading {
        let o = self.offset();
        if let Some(r) = replies.iter().find(|r| self.is_echo(r)) {
            let percent = r.get(o + self.percent_at).copied().unwrap_or(0);
            let charging = r.get(o + self.charging_at) == Some(&1);
            if percent == 0 && !charging {
                return Reading::Asleep;
            }
            return Reading::Ok { percent, charging };
        }
        if replies.iter().any(|r| r.get(o..o + 2) == Some(&[0xff, 0xaa][..])) {
            Reading::Asleep
        } else {
            Reading::NoReply
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Reading {
    Ok { percent: u8, charging: bool },
    Asleep,
    NoReply,
}

/// One vendor-defined HID entry a backend found.
pub struct Candidate<D> {
    pub pid: u16,
    /// The USB interface number hidapi reports (-1 if unknown).
    pub usb_interface: i32,
    /// Entries of one physical interface share this key; "asleep" ends that interface, not the search.
    pub interface: String,
    pub label: String,
    pub device: D,
}

/// A HID backend under test (macOS: iokit or hidapi; Windows: hidapi).
pub trait Backend {
    type Device;
    fn name(&self) -> &'static str;
    /// Vendor-defined entries of the vendor's devices; nothing is opened.
    fn list(&mut self, log: &mut Vec<String>) -> Vec<Candidate<Self::Device>>;
    /// Writes `packet` to a freshly opened device and collects input reports until `done` or `TIMEOUT`.
    fn query(
        &mut self,
        device: &Self::Device,
        target: &Target,
        done: &dyn Fn(&[Vec<u8>]) -> bool,
    ) -> Result<Vec<Vec<u8>>, String>;
}

/// The folder of the device lock file: the Mac app's on macOS, `%LOCALAPPDATA%\squire-gear` on Windows (the
/// folder docs/windows.md plans for squire-io).
fn lock_dir() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_default();
    if cfg!(windows) {
        var("LOCALAPPDATA").join("squire-gear")
    } else {
        var("HOME").join("Library/Application Support/squire-gear")
    }
}

/// The lock file every Squire process holds around a device session, so the spike never interleaves with them.
/// Best effort: without the file the read runs unlocked.
fn with_device_lock<T>(body: impl FnOnce() -> T) -> T {
    let dir = lock_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("squire-gear-device.lock"));
    // released when `file` is dropped at the end of this function
    if let Ok(f) = &file {
        let _ = f.lock();
    }
    body()
}

/// One read of both devices: each route in order, each interface until one answers.
pub fn read_all<B: Backend>(backend: &mut B, debug: bool) -> Vec<(&'static str, Reading, String)> {
    with_device_lock(|| {
        let mut log = Vec::new();
        let candidates = backend.list(&mut log);
        let mut out = Vec::new();
        for device in ["keyboard", "mouse"] {
            let mut best = (Reading::NoReply, String::from("not found"));
            'routes: for target in TARGETS.iter().filter(|t| t.device == device) {
                let mut asleep_interfaces: Vec<&str> = Vec::new();
                // Windows lists each collection with a path of its own, the receiver's other interfaces included:
                // only the interface the protocol uses is written to (CLAUDE.md, Protocol)
                let interface_ok = |c: &Candidate<B::Device>| !cfg!(windows) || c.usb_interface == target.interface;
                for c in candidates.iter().filter(|c| c.pid == target.pid && interface_ok(c)) {
                    if asleep_interfaces.contains(&c.interface.as_str()) {
                        continue;
                    }
                    let replies = backend.query(&c.device, target, &|r| target.echoed(r));
                    let reading = match &replies {
                        Ok(r) => target.interpret(r),
                        Err(e) => {
                            log.push(format!("{} {}: {e}", target.route, c.label));
                            Reading::NoReply
                        }
                    };
                    if let Ok(r) = &replies {
                        for reply in r {
                            log.push(format!(
                                "{} {} < {}",
                                target.route,
                                c.label,
                                hex(&reply[..reply.len().min(16)])
                            ));
                        }
                    }
                    match reading {
                        Reading::Ok { .. } => {
                            best = (reading, format!("{} {}", target.route, c.label));
                            break 'routes;
                        }
                        Reading::Asleep => {
                            best = (reading, format!("{} {}", target.route, c.label));
                            asleep_interfaces.push(&c.interface);
                        }
                        Reading::NoReply => {}
                    }
                }
            }
            out.push((device, best.0, best.1));
        }
        if debug {
            log.iter().for_each(|l| eprintln!("  {l}"));
        }
        out
    })
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

/// Resident memory of this process in KB, from `ps` (macOS) or `tasklist` (Windows): enough to see a leak over
/// many reads. 0 if unknown.
fn rss_kb() -> u64 {
    let pid = std::process::id().to_string();
    let output = if cfg!(windows) {
        // CSV without header: "hid-spike.exe","1234","Console","1","12,345 K"
        std::process::Command::new("tasklist")
            .args(["/fi", &format!("PID eq {pid}"), "/fo", "csv", "/nh"])
            .output()
    } else {
        std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &pid])
            .output()
    };
    let text = output
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let field = text.trim().rsplit("\",\"").next().unwrap_or("");
    let digits: String = field
        .chars()
        .take_while(|c| *c != 'K')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(0)
}

/// Reads `repeat` times, each on a new worker thread (polling happens off the main thread), and prints a summary.
fn repeat<B: Backend + Send + 'static>(backend: B, repeat: usize, pause: Duration, debug: bool) {
    let name = backend.name();
    let backend = Arc::new(Mutex::new(backend));
    let (rss_start, start) = (rss_kb(), Instant::now());
    let (mut ok, mut slowest) = (0usize, Duration::ZERO);
    for i in 1..=repeat {
        let b = Arc::clone(&backend);
        let t0 = Instant::now();
        let result = std::thread::spawn(move || read_all(&mut *b.lock().unwrap(), debug))
            .join()
            .expect("read thread panicked");
        let took = t0.elapsed();
        slowest = slowest.max(took);
        let line: Vec<String> = result
            .iter()
            .map(|(d, r, via)| match r {
                Reading::Ok { percent, charging } => {
                    format!("{d} {percent}%{} ({via})", if *charging { " charging" } else { "" })
                }
                Reading::Asleep => format!("{d} asleep ({via})"),
                Reading::NoReply => format!("{d} – ({via})"),
            })
            .collect();
        if result.iter().all(|(_, r, _)| matches!(r, Reading::Ok { .. })) {
            ok += 1;
        }
        println!("{name} {i}/{repeat}: {} [{} ms]", line.join(", "), took.as_millis());
        std::thread::sleep(pause);
    }
    println!(
        "{name}: {ok}/{repeat} reads with both values, slowest {} ms, total {:.1} s, rss {} KB -> {} KB",
        slowest.as_millis(),
        start.elapsed().as_secs_f64(),
        rss_start,
        rss_kb()
    );
}

pub fn run(args: Vec<String>) {
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let count = value("--repeat").and_then(|v| v.parse().ok()).unwrap_or(1);
    let pause = Duration::from_millis(value("--pause").and_then(|v| v.parse().ok()).unwrap_or(200));
    let debug = args.iter().any(|a| a == "--debug");
    if args.iter().any(|a| a == "--list") {
        crate::hidapi_backend::list_all();
        return;
    }
    let default = if cfg!(windows) { "hidapi" } else { "iokit" };
    match value("--backend").as_deref().unwrap_or(default) {
        #[cfg(target_os = "macos")]
        "iokit" => repeat(crate::iokit::IoKit, count, pause, debug),
        "hidapi" => repeat(crate::hidapi_backend::HidApiBackend::new(), count, pause, debug),
        other => eprintln!("unknown backend {other} (macOS: iokit or hidapi; Windows: hidapi)"),
    }
}
