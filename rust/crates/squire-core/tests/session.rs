//! Sessions against fake devices: the session tests of test_squire.py (EchoTests, QueryTests, RealCaptureTests,
//! read_all, ModelIdentityTests, Bluetooth merge, ReadMouseSettingsTests, the write tests of LED, power, sensor,
//! polling, lift-off / surface, DPI and the keyboard), plus two receivers where one answers only `ff aa`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use squire_core::battery::Battery;
use squire_core::capabilities::kb_lighting::LightingOptions;
use squire_core::hex;
use squire_core::protocol::Status;
use squire_core::registry::{Connection, Registry};
use squire_core::routes::Target;
use squire_core::session::{best_reading, Sessions, WriteResult, CHUNK_REPEAT_PAUSE};
use squire_core::settings::Settings;
use squire_core::transport::{Clock, DeviceInfo, HidDevice, OpenError, Transport, DRAIN_TIMEOUT_MS};

const KB: &str = "falchion-rx-lp";
const MS: &str = "keris-ii-origin";
const OMNI: u16 = 0x1ace;
const VID: u16 = 0x0b05;

// --- fakes ---------------------------------------------------------------------------------------------------------

/// Answers one written packet (report ID or 00 first) with the reports the device sends back.
trait Answer {
    fn answer(&mut self, path: &str, packet: &[u8]) -> Vec<Vec<u8>>;
}

/// A device given as a closure.
struct Script<F>(F);

impl<F: FnMut(&str, &[u8]) -> Vec<Vec<u8>>> Answer for Script<F> {
    fn answer(&mut self, path: &str, packet: &[u8]) -> Vec<Vec<u8>> {
        (self.0)(path, packet)
    }
}

/// A transport listing `infos`; every opened path talks to `device`.
struct Fake<A> {
    infos: Vec<DeviceInfo>,
    device: RefCell<A>,
    sent: RefCell<Vec<Vec<u8>>>,
    opened: RefCell<Vec<String>>,
    denied: Vec<String>,
    /// Windows: a path is one collection (`col<n>`) and refuses every report ID but its own.
    collections: bool,
    /// What the receiver answers to its pair list read (`01 a0`, not passed to `device` and not in `sent`):
    /// the owner's capture by default, `None` = silence.
    pair_list: Option<Vec<u8>>,
    /// Every path the pair list was read on.
    pair_reads: RefCell<Vec<String>>,
}

impl<A: Answer> Fake<A> {
    fn new(infos: Vec<DeviceInfo>, device: A) -> Self {
        Fake {
            infos,
            device: RefCell::new(device),
            sent: RefCell::new(Vec::new()),
            opened: RefCell::new(Vec::new()),
            denied: Vec::new(),
            collections: false,
            pair_list: Some(pair_list_capture()),
            pair_reads: RefCell::new(Vec::new()),
        }
    }

    /// The same transport whose receiver answers its pair list with these slots (pid, report ID).
    fn paired(mut self, slots: &[(u16, u8)]) -> Self {
        let mut payload = vec![0xa0, 0x00, slots.len() as u8, 0x00];
        for (pid, rid) in slots {
            payload.extend(pid.to_le_bytes());
            payload.extend([*rid, 0x00]);
        }
        let mut reply = vec![0x01];
        reply.extend(payload);
        reply.resize(64, 0);
        self.pair_list = Some(reply);
        self
    }

    /// The Omni's vendor interface only.
    fn omni(device: A) -> Self {
        Fake::new(vec![info("omni", OMNI, 0xff00, 2)], device)
    }

    /// The sent packets' bytes `from..to` as hex.
    fn sent(&self, from: usize, to: usize) -> Vec<String> {
        self.sent.borrow().iter().map(|p| hex::format(&p[from..to])).collect()
    }
}

/// Whether a Windows collection path (`col<n>`, or a real one with `&COL0n#`) takes this report ID.
fn collection_takes(path: &str, report_id: u8) -> bool {
    path == format!("col{report_id}") || path.to_ascii_uppercase().contains(&format!("&COL{report_id:02}#"))
}

fn info(path: &str, pid: u16, usage_page: u16, interface: i32) -> DeviceInfo {
    DeviceInfo {
        path: path.into(),
        vendor_id: VID,
        product_id: pid,
        usage_page,
        interface: Some(interface),
    }
}

struct FakeDev<'f, A> {
    fake: &'f Fake<A>,
    path: String,
    replies: VecDeque<Vec<u8>>,
}

impl<A: Answer> HidDevice for FakeDev<'_, A> {
    fn write(&mut self, data: &[u8]) -> Result<usize, String> {
        if self.fake.collections && !collection_takes(&self.path, data[0]) {
            return Err("WriteFile: Incorrect function.".into());
        }
        if data[..2] == [0x01, 0xa0] {
            // the receiver's own read: the receiver answers, not a device
            self.fake.pair_reads.borrow_mut().push(self.path.clone());
            self.replies = self.fake.pair_list.clone().into_iter().collect();
            return Ok(data.len());
        }
        self.fake.sent.borrow_mut().push(data.to_vec());
        self.replies = self.fake.device.borrow_mut().answer(&self.path, data).into();
        Ok(data.len())
    }

    fn read(&mut self, timeout_ms: NonZeroU32) -> Result<Vec<u8>, String> {
        if timeout_ms == DRAIN_TIMEOUT_MS {
            return Ok(Vec::new()); // nothing stale
        }
        Ok(self.replies.pop_front().unwrap_or_default())
    }
}

impl<A: Answer> Transport for Fake<A> {
    fn enumerate(&self, vendor_id: u16, product_id: u16) -> Vec<DeviceInfo> {
        assert_eq!(vendor_id, VID);
        self.infos
            .iter()
            .filter(|i| i.product_id == product_id)
            .cloned()
            .collect()
    }

    fn open(&self, path: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
        if self.denied.iter().any(|d| d == path) {
            return Err(OpenError::PermissionDenied(format!("Permission denied: {path}")));
        }
        self.opened.borrow_mut().push(path.into());
        Ok(Box::new(FakeDev {
            fake: self,
            path: path.into(),
            replies: VecDeque::new(),
        }))
    }
}

/// A transport that must not be touched (dry runs with fixed packets).
struct NoTransport;

impl Transport for NoTransport {
    fn enumerate(&self, _: u16, _: u16) -> Vec<DeviceInfo> {
        panic!("a dry run must not enumerate")
    }

    fn open(&self, _: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
        panic!("a dry run must not open")
    }
}

/// One open device with scripted replies, for single exchanges (QueryTests' FakeDevice).
#[derive(Default)]
struct Scripted {
    replies: VecDeque<Vec<u8>>,
    written: Vec<Vec<u8>>,
    fail_lengths: Vec<usize>,
}

impl Scripted {
    fn new(replies: Vec<Vec<u8>>) -> Self {
        Scripted {
            replies: replies.into(),
            ..Default::default()
        }
    }
}

impl HidDevice for Scripted {
    fn write(&mut self, data: &[u8]) -> Result<usize, String> {
        self.written.push(data.to_vec());
        if self.fail_lengths.contains(&data.len()) {
            return Err("-1".into());
        }
        Ok(data.len())
    }

    fn read(&mut self, timeout_ms: NonZeroU32) -> Result<Vec<u8>, String> {
        if timeout_ms == DRAIN_TIMEOUT_MS {
            return Ok(Vec::new());
        }
        Ok(self.replies.pop_front().unwrap_or_default())
    }
}

/// A clock that only notes how long it was asked to wait.
#[derive(Clone, Default)]
struct NoWait(Arc<Mutex<Vec<Duration>>>);

impl Clock for NoWait {
    fn sleep(&self, duration: Duration) {
        self.0.lock().unwrap().push(duration);
    }
}

fn sessions() -> Sessions {
    Sessions::new(Registry::bundled().unwrap())
        .unwrap()
        .with_clock(Box::new(NoWait::default()))
}

/// A reply echoing `command`, with `fields` (index relative to the echo) set; 64 bytes with a report ID, else 63.
fn reply(rid: Option<u8>, command: &[u8], fields: &[(usize, u8)]) -> Vec<u8> {
    let mut payload = vec![0u8; 63];
    payload[..command.len()].copy_from_slice(command);
    for &(i, v) in fields {
        payload[i] = v;
    }
    rid.into_iter().chain(payload).collect()
}

fn ffaa(rid: u8) -> Vec<u8> {
    reply(Some(rid), &[0xff, 0xaa], &[])
}

fn kb_reply(pct: u8, charging: u8, rid: Option<u8>) -> Vec<u8> {
    reply(rid, &[0x12, 0x01], &[(5, pct), (8, charging), (10, pct)])
}

fn mouse_reply(pct: u8, charging: u8, rid: Option<u8>) -> Vec<u8> {
    reply(rid, &[0x12, 0x07], &[(4, pct), (9, charging)])
}

fn target(s: &Sessions, device: &str, connection: Connection) -> Target {
    s.target(device, connection).unwrap().clone()
}

fn mouse_settings(s: &Settings) -> &squire_core::settings::MouseSettings {
    match s {
        Settings::Mouse(m) => m,
        Settings::Keyboard(_) => panic!("a keyboard's settings"),
    }
}

// --- the fake Keris (mouse) ----------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum SaveReply {
    Echo,
    FfAa,
    Silence,
}

/// A Keris on the Omni that keeps its settings like the real one (the fakes of SetLedTests, PowerAndSensorWriteTests,
/// LiftoffWriteTests and DpiWriteTests in one).
struct Keris {
    awake: bool,
    pct: u8,
    off: u8,
    warn: u8,
    logo: [u8; 5],
    poll: u8,
    snap: u8,
    tune: i16,
    surface: u8,
    params: [u8; 3],
    lift: u8,
    keep_surface: bool,
    xy: [[u32; 2]; 4],
    colors: [[u8; 3]; 4],
    stage: u8,
    count: u8,
    /// Writes with these two first bytes are ignored (no reply, nothing kept).
    stubborn: Vec<[u8; 2]>,
    save: SaveReply,
}

impl Default for Keris {
    fn default() -> Self {
        Keris {
            awake: true,
            pct: 80,
            off: 0x02,
            warn: 20,
            logo: [0x02, 50, 0xff, 0x00, 0x00],
            poll: 0x63,
            snap: 0,
            tune: 0,
            surface: 0x01,
            params: [0x1c, 0x34, 0x16],
            lift: 0,
            keep_surface: true,
            xy: [[400, 400], [800, 800], [650, 650], [3200, 3200]],
            colors: [[0xff, 0, 0], [0xc1, 0x00, 0xff], [0, 0, 0], [0x31, 0xff, 0x00]],
            stage: 4,
            count: 4,
            stubborn: Vec::new(),
            save: SaveReply::Echo,
        }
    }
}

impl Answer for Keris {
    fn answer(&mut self, _: &str, packet: &[u8]) -> Vec<Vec<u8>> {
        assert_eq!(packet[0], 0x03, "mouse traffic on the Omni uses report ID 03");
        let cmd = &packet[1..];
        let r = |command: &[u8], fields: &[(usize, u8)]| vec![reply(Some(0x03), command, fields)];
        if !self.awake {
            return vec![ffaa(0x03)];
        }
        if self.stubborn.iter().any(|p| cmd[..2] == p[..]) {
            return Vec::new();
        }
        let ok = r(&cmd[..2], &[]);
        match cmd[..3] {
            [0x12, 0x07, _] => r(&cmd[..2], &[(4, self.pct), (5, self.off), (6, self.warn)]),
            [0x12, 0x00, _] => r(
                &cmd[..2],
                &[
                    (4, 2),
                    (6, 7),
                    (10, 0),
                    (11, self.stage),
                    (14, 10),
                    (16, 1),
                    (18, self.count),
                ],
            ),
            [0x12, 0x04, 0x00] => {
                let t = self.tune as u16;
                r(
                    &cmd[..3],
                    &[
                        (12, self.poll),
                        (14, 2),
                        (16, self.snap),
                        (18, t as u8),
                        (19, (t >> 8) as u8),
                    ],
                )
            }
            [0x12, 0x04, 0x02] => {
                let mut fields = Vec::new();
                for (i, xy) in self.xy.iter().enumerate() {
                    for (j, v) in xy.iter().enumerate() {
                        let v = (v - 50) / 50;
                        fields.push((4 + 4 * i + 2 * j, v as u8));
                        fields.push((5 + 4 * i + 2 * j, (v >> 8) as u8));
                    }
                }
                r(&cmd[..3], &fields)
            }
            [0x12, 0x04, 0x03] => {
                let fields: Vec<(usize, u8)> = self
                    .colors
                    .iter()
                    .flatten()
                    .enumerate()
                    .map(|(i, &b)| (4 + i, b))
                    .collect();
                r(&cmd[..3], &fields)
            }
            [0x12, 0x03, 0x00] => {
                let [mode, bright, red, green, blue] = self.logo;
                r(&cmd[..3], &[(4, mode), (5, bright), (6, red), (7, green), (8, blue)])
            }
            [0x12, 0x06, _] => {
                let none = self.surface == 0xff;
                r(
                    &cmd[..2],
                    &[
                        (4, u8::from(!none)),
                        (5, if none { 0xff } else { 0 }),
                        (6, self.surface),
                        (7, self.lift),
                        (8, self.params[0]),
                        (9, self.params[1]),
                        (10, self.params[2]),
                    ],
                )
            }
            [0x51, 0x28, _] => {
                self.logo.copy_from_slice(&cmd[4..9]);
                ok
            }
            [0x51, 0x37, _] => {
                (self.off, self.warn) = (cmd[4], cmd[6]);
                ok
            }
            [0x51, 0x31, 0x04] => {
                self.poll = (self.poll & 0xf8) | cmd[4]; // the high nibble stays, like the real one
                ok
            }
            [0x51, 0x31, 0x06] => {
                self.snap = cmd[4];
                ok
            }
            [0x51, 0x31, 0x0b] => {
                self.tune = i16::from_le_bytes([cmd[4], cmd[5]]);
                ok
            }
            [0x51, 0x31, 0x09] => {
                self.stage = cmd[4];
                ok
            }
            [0x51, 0x31, 0x0a] => {
                self.count = cmd[4];
                ok
            }
            [0x51, 0x31, stage] if stage < 4 => {
                let v = u32::from(u16::from_le_bytes([cmd[4], cmd[5]])) * 50 + 50;
                self.xy[stage as usize] = [v, v];
                self.colors[stage as usize].copy_from_slice(&cmd[6..9]);
                ok
            }
            [0x51, 0x35, _] => {
                self.lift = cmd[5];
                if !self.keep_surface || cmd[2] != 0 {
                    (self.surface, self.params) = (0xff, [0, 0, 0]); // G-Helper's packet: the surface is gone
                } else {
                    self.surface = cmd[4];
                    self.params.copy_from_slice(&cmd[7..10]);
                }
                ok
            }
            [0x50, 0x03, _] => match self.save {
                SaveReply::Echo => ok,
                SaveReply::FfAa => vec![ffaa(0x03)],
                SaveReply::Silence => Vec::new(),
            },
            _ => Vec::new(),
        }
    }
}

// --- the fake Falchion (keyboard) ----------------------------------------------------------------------------------

/// A Falchion on the Omni (KeyboardWriteTests.make): keeps effect, sleep and warning; never reports a colour. A
/// lighting chunk with index `refuse_chunk` is answered only with `ff aa`, the first `refusals` times.
struct Falchion {
    awake: bool,
    keep: bool,
    save_echo: bool,
    refuse_chunk: Option<u8>,
    refusals: usize,
    refused: usize,
    effect: u8,
    sleep: u8,
    warn: u8,
}

impl Default for Falchion {
    fn default() -> Self {
        Falchion {
            awake: true,
            keep: true,
            save_echo: true,
            refuse_chunk: None,
            refusals: 99,
            refused: 0,
            effect: 0x03,
            sleep: 0x02,
            warn: 20,
        }
    }
}

impl Answer for Falchion {
    fn answer(&mut self, _: &str, packet: &[u8]) -> Vec<Vec<u8>> {
        assert_eq!(packet[0], 0x02, "keyboard traffic must use report ID 02");
        let cmd = &packet[1..];
        let r = |command: &[u8], fields: &[(usize, u8)]| reply(Some(0x02), command, fields);
        if !self.awake {
            return vec![ffaa(0x02)];
        }
        match cmd[..2] {
            [0x12, 0x01] => vec![r(&cmd[..2], &[(5, 71), (6, self.sleep), (9, self.warn), (10, 71)])],
            [0x12, 0x00] => vec![r(&cmd[..2], &[(9, self.effect), (10, 1)])],
            [0x51, 0x2c] | [0x51, 0x38] | [0x51, 0x3a] => {
                let refused = cmd[1] == 0x2c && Some(cmd[3]) == self.refuse_chunk && self.refused < self.refusals;
                if self.keep && !refused {
                    match cmd[1] {
                        0x2c => self.effect = cmd[2],
                        0x38 => self.sleep = cmd[4],
                        _ => self.warn = cmd[4],
                    }
                }
                // the receiver answers ff aa first (provisional), then the echo (chunk writes: up to [3])
                let echo = if refused {
                    self.refused += 1;
                    ffaa(0x02)
                } else {
                    r(&cmd[..4], &[])
                };
                vec![ffaa(0x02), echo]
            }
            [0x50, 0x55] if self.save_echo => vec![r(&cmd[..2], &[])],
            [0xc0, 0x81] => vec![ffaa(0x02)], // per-key colours: never acknowledged here
            _ => Vec::new(),
        }
    }
}

// --- EchoTests -----------------------------------------------------------------------------------------------------

#[test]
fn a_late_zone_reply_is_not_taken_for_the_next_zone() {
    let s = sessions();
    let logo = reply(Some(0x03), &[0x12, 0x03, 0x00, 0x00, 0x02, 0x32, 0xff, 0x00, 0x10], &[]);
    let wheel = reply(Some(0x03), &[0x12, 0x03, 0x01, 0x00, 0x00, 0x48, 0x00, 0x00, 0xff], &[]);
    let mut dev = Scripted::new(vec![logo, wheel]);
    let wheel_read = s.registry().by_id(MS).unwrap().read("led_wheel").unwrap().to_vec();
    let ex = s
        .exchange(&mut dev, &target(&s, MS, Connection::Omni), &wheel_read, false)
        .unwrap();
    assert_eq!(
        (ex.status, hex::format(&ex.payload()[..3])),
        (Status::Ok, "12 03 01".into())
    );
}

#[test]
fn a_late_lighting_echo_is_not_taken_for_the_next_write() {
    let s = sessions();
    let caps = s.allowlist().capabilities(KB).unwrap();
    let lighting = caps.kb_lighting().unwrap();
    let options = LightingOptions {
        color: Some("#00ff00".into()),
        ..Default::default()
    };
    let static_ = lighting
        .packets(&lighting.value("static", 50, &options).unwrap())
        .unwrap()
        .remove(0);
    let late = reply(Some(0x02), &[0x51, 0x2c, 0x03, 0x00], &[]); // the reactive write sent before
    let echo = reply(Some(0x02), &static_, &[]);
    let mut dev = Scripted::new(vec![late, echo]);
    let ex = s
        .exchange(&mut dev, &target(&s, KB, Connection::Omni), &static_, true)
        .unwrap();
    assert_eq!(
        (ex.status, hex::format(&ex.payload()[..4])),
        (Status::Ok, "51 2c 00 00".into())
    );
}

// --- QueryTests ----------------------------------------------------------------------------------------------------

fn query(replies: Vec<Vec<u8>>, device: &str) -> Battery {
    let s = sessions();
    s.query(&mut Scripted::new(replies), &target(&s, device, Connection::Omni))
        .unwrap()
}

#[test]
fn query_keyboard_and_mouse() {
    let b = query(vec![kb_reply(82, 0, Some(2))], KB);
    assert_eq!((b.percent, b.charging, b.status.as_str()), (Some(82), false, "ok"));
    let b = query(vec![kb_reply(55, 1, None)], KB); // without the report ID in the reply
    assert_eq!((b.percent, b.charging), (Some(55), true));
    let mut r = kb_reply(70, 0, Some(2));
    r[1 + 10] = 0xff; // invalid percentage byte: falls back to [5]
    assert_eq!(query(vec![r], KB).percent, Some(70));
    let b = query(vec![mouse_reply(64, 1, Some(3))], MS);
    assert_eq!((b.percent, b.charging), (Some(64), true));
}

#[test]
fn query_skips_unrelated_reports_and_ff_aa_is_provisional() {
    let event = reply(Some(0x03), &[0x12, 0x01, 0x05], &[]); // button event, not our echo
    assert_eq!(query(vec![event, mouse_reply(40, 0, Some(3))], MS).percent, Some(40));
    let b = query(vec![ffaa(0x03)], MS);
    assert_eq!((b.percent, b.status.as_str()), (None, "asleep"));
    // seen on real hardware: 02 ff aa immediately followed by the real reply
    let b = query(vec![ffaa(0x02), kb_reply(78, 0, Some(2))], KB);
    assert_eq!((b.percent, b.status.as_str()), (Some(78), "ok"));
}

#[test]
fn query_zero_percent() {
    assert_eq!(query(vec![mouse_reply(0, 0, Some(3))], MS).status, "asleep");
    let b = query(vec![mouse_reply(0, 1, Some(3))], MS);
    assert_eq!((b.percent, b.charging, b.status.as_str()), (Some(0), true, "ok"));
}

#[test]
fn query_no_response_and_write_failure() {
    assert_eq!(query(vec![], KB).status, "no-response");
    let s = sessions();
    let mut dev = Scripted {
        fail_lengths: vec![64, 65],
        ..Default::default()
    };
    let b = s.query(&mut dev, &target(&s, KB, Connection::Omni)).unwrap();
    assert_eq!(b.status, "error");
}

#[test]
fn wired_mouse_falls_back_to_64_bytes() {
    let s = sessions();
    let mut dev = Scripted {
        replies: vec![mouse_reply(33, 0, None)].into(),
        fail_lengths: vec![65],
        ..Default::default()
    };
    let b = s.query(&mut dev, &target(&s, MS, Connection::Wired)).unwrap();
    assert_eq!(dev.written.iter().map(Vec::len).collect::<Vec<_>>(), [65, 64]);
    assert_eq!(b.percent, Some(33));
}

// --- RealCaptureTests ----------------------------------------------------------------------------------------------

#[test]
fn real_capture_vectors() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../protocol.json");
    let data: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let s = sessions();
    let vectors = data["vectors"].as_array().unwrap();
    assert!(!vectors.is_empty());
    for v in vectors {
        // protocol.json vectors name the device by kind
        let device = if v["device"] == "keyboard" { KB } else { MS };
        let connection = if v["report_id"].is_null() {
            Connection::Wired
        } else {
            Connection::Omni
        };
        let reply = hex::parse(v["reply"].as_str().unwrap()).unwrap();
        let b = s
            .query(&mut Scripted::new(vec![reply]), &target(&s, device, connection))
            .unwrap();
        let expect = &v["expect"];
        assert_eq!(b.percent.map(u64::from), expect["percent"].as_u64(), "{v}");
        assert_eq!(b.charging, expect["charging"].as_bool().unwrap(), "{v}");
        assert_eq!(b.low_warning.map(u64::from), expect["low_warning"].as_u64(), "{v}");
    }
}

// --- EnumerateAndReadAllTests --------------------------------------------------------------------------------------

/// Both devices answer on whatever path they are asked: the keyboard 90 %, the mouse 12 %, wired 55 %.
fn both() -> Script<impl FnMut(&str, &[u8]) -> Vec<Vec<u8>>> {
    Script(|_: &str, packet: &[u8]| match packet[0] {
        0x02 => vec![kb_reply(90, 0, Some(2))],
        0x03 => vec![mouse_reply(12, 0, Some(3))],
        _ => vec![mouse_reply(55, 0, None)],
    })
}

/// macOS lists one entry per collection; the same path for the vendor interface.
fn omni_collections() -> Vec<DeviceInfo> {
    vec![
        info("omni-if2", OMNI, 0xff00, 2),
        info("omni-if2", OMNI, 0xff01, 2),
        info("omni-if0", OMNI, 0x0001, 0),
    ]
}

#[test]
fn paths_dedupe_and_skip_input_collections() {
    let fake = Fake::new(omni_collections(), both());
    assert_eq!(
        squire_core::transport::enumerate_paths(&fake, VID, OMNI, Some(2)),
        ["omni-if2"]
    );
}

#[test]
fn read_all_via_omni() {
    let fake = Fake::new(omni_collections(), both());
    let results = sessions().read_all(&fake, None).unwrap();
    let got: Vec<_> = results.iter().map(|b| (b.device.as_str(), b.percent)).collect();
    assert_eq!(got, [(KB, Some(90)), (MS, Some(12))]);
    assert!(fake.opened.borrow().iter().all(|p| p == "omni-if2"));
    assert!(fake.sent.borrow().iter().all(|p| p[1] == 0x12)); // battery reads only
}

/// The Raikiri II on its dongle (PC mode): the battery read goes out as report b0 on interface 4, 64 bytes, and
/// its reply's [4] / [9] are level and charging (Gear Link's WebHID page).
#[test]
fn a_gamepad_on_its_dongle_answers_with_report_b0() {
    let fake = Fake::new(
        vec![info("raikiri-if4", 0x1c92, 0xff03, 4)],
        Script(|_: &str, packet: &[u8]| match packet {
            [0xb0, 0x12, 0x04, 0x00, 0x00, ..] => vec![reply(Some(0xb0), &packet[1..5], &[(4, 60), (6, 20), (9, 1)])],
            _ => Vec::new(),
        }),
    );
    let results = sessions().read_batteries(&fake).unwrap();
    let got: Vec<_> = results
        .iter()
        .map(|b| (b.device.as_str(), b.connection.as_str(), b.percent, b.charging))
        .collect();
    assert_eq!(got, [("raikiri-ii", "dongle", Some(60), true)]);
    let sent = fake.sent.borrow();
    assert!(
        sent.iter()
            .all(|p| p.len() == 64 && p[..5] == [0xb0, 0x12, 0x04, 0x00, 0x00]),
        "{sent:?}"
    );
}

/// The Raikiri II's power write (Gear Link's `setPowerConfig`): `51 05 00 00 <sleep> <warning %> <full-charge
/// light>`, the light sent as the battery read just before shows it; read back from that read's [5] / [6]; saved
/// with the controller's own `52 01` (not the mouse's 50 03). Confirmed by #101 (protocol.json `user_reports`).
#[test]
fn a_gamepad_power_write_keeps_its_full_charge_light_and_saves_with_52_01() {
    // the controller: sleep 3 min (02), warning 20 %, full-charge light on (01)
    let mut state = [0x02u8, 20, 0x01];
    let fake = Fake::new(
        vec![info("raikiri-if4", 0x1c92, 0xff03, 4)],
        Script(move |_: &str, packet: &[u8]| match packet {
            [0xb0, 0x12, 0x04, 0x00, 0x00, ..] => vec![reply(
                Some(0xb0),
                &packet[1..5],
                &[(4, 60), (5, state[0]), (6, state[1]), (11, state[2])],
            )],
            [0xb0, 0x51, 0x05, 0x00, 0x00, sleep, warning, light, ..] => {
                state = [*sleep, *warning, *light];
                vec![reply(Some(0xb0), &packet[1..3], &[])]
            }
            [0xb0, 0x52, 0x01, ..] => vec![reply(Some(0xb0), &packet[1..3], &[])],
            _ => Vec::new(),
        }),
    );
    let s = sessions();
    let power = s.allowlist().capabilities("raikiri-ii").unwrap().power().unwrap();
    assert_eq!(
        power.power_off_minutes(),
        [Some(1), Some(2), Some(3), Some(5), Some(10), None]
    );
    assert_eq!(power.warning_levels(), [0, 10, 20, 30, 40, 50]);
    assert!(power.change(Some(5), 25).is_err(), "not a level Gear Link offers");
    assert!(power.change(Some(4), 20).is_err(), "not a delay Gear Link offers");
    assert!(power.command(Some(5), 30).is_err(), "the light byte needs a read first");
    let change = power.change(Some(5), 30).unwrap();
    let result = s.write_verified(&fake, &change, "raikiri-ii", true, false).unwrap();
    assert_eq!(result.status, "ok", "{result:?}");
    assert!(result.saved);
    assert_eq!(
        result.before,
        Some(json!({"sleep_minutes": 3, "low_warning": 20, "full_charge_light": 1}))
    );
    assert_eq!(
        result.after,
        Some(json!({"sleep_minutes": 5, "low_warning": 30, "full_charge_light": 1}))
    );
    let writes: Vec<String> = fake
        .sent
        .borrow()
        .iter()
        .filter(|p| p[1] != 0x12)
        .map(|p| hex::format(&p[..8]))
        .collect();
    assert_eq!(writes, ["b0 51 05 00 00 03 1e 01", "b0 52 01 00 00 00 00 00"]);
    // never warn = 0, offered by the controller
    let never = power.change(None, 0).unwrap();
    let result = s.write_verified(&fake, &never, "raikiri-ii", false, false).unwrap();
    assert_eq!(
        result.after,
        Some(json!({"sleep_minutes": null, "low_warning": 0, "full_charge_light": 1}))
    );
}

/// The Raikiri II's lights (Gear Link's `setLighting`, confirmed by #101): `51 04 <zone> 00 <effect> <brightness>
/// <r g b> <direction> <random> <speed>`, zone 00 = every zone at once; read back from `12 03 <zone> 00` (01 left,
/// 02 right, 03 logo), whose [4..11] show the same fields.
#[test]
fn a_gamepad_lights_one_zone_or_all_and_reads_each_back() {
    // per zone: effect, brightness, r g b, direction, random, speed; left breathing, right and logo static
    let zones = std::rc::Rc::new(std::cell::RefCell::new([
        [0x01u8, 50, 0x00, 0x00, 0xff, 0, 0, 0x2d],
        [0x00, 50, 0xff, 0xff, 0xff, 0, 0, 0x2d],
        [0x00, 50, 0xff, 0xff, 0xff, 0, 0, 0x2d],
    ]));
    let state = zones.clone();
    let fake = Fake::new(
        vec![info("raikiri-if4", 0x1c92, 0xff03, 4)],
        Script(move |_: &str, packet: &[u8]| {
            let mut z = state.borrow_mut();
            match packet {
                [0xb0, 0x12, 0x04, 0x00, 0x00, ..] => {
                    vec![reply(Some(0xb0), &packet[1..5], &[(4, 60), (5, 2), (6, 20)])]
                }
                [0xb0, 0x12, 0x03, zone @ 1..=3, 0x00, ..] => {
                    let fields: Vec<(usize, u8)> = (0..8).map(|i| (4 + i, z[usize::from(*zone) - 1][i])).collect();
                    vec![reply(Some(0xb0), &packet[1..5], &fields)]
                }
                [0xb0, 0x51, 0x04, zone, 0x00, rest @ ..] => {
                    let value: [u8; 8] = rest[..8].try_into().unwrap();
                    match zone {
                        0 => *z = [value; 3],
                        1..=3 => z[usize::from(*zone) - 1] = value,
                        _ => panic!("zone {zone}"),
                    }
                    vec![reply(Some(0xb0), &packet[1..3], &[])]
                }
                _ => Vec::new(),
            }
        }),
    );
    let s = sessions();
    let settings = s.read_settings(&fake, "raikiri-ii").unwrap();
    let k = settings.keyboard().unwrap();
    assert_eq!(
        json!(k.lights["left"]),
        json!({"effect": "breathing", "brightness": 50, "color": "#0000ff", "direction": "clockwise",
               "random": false, "speed": "normal"})
    );
    let lights = s
        .allowlist()
        .capabilities("raikiri-ii")
        .unwrap()
        .pad_lighting()
        .unwrap();
    assert_eq!(lights.zones(), ["all", "left", "right", "logo"]);
    assert!(
        lights.change("left", "rainbow", 100, "#ffffff", None, None).is_err(),
        "rainbow is for all zones"
    );
    assert!(lights
        .change("logo", "static", 100, "#ffffff", None, Some("clockwise"))
        .is_err());
    assert!(lights
        .change("logo", "static", 100, "#ffffff", Some("none"), None)
        .is_err());
    assert!(
        lights.change("logo", "battery", 100, "#ffffff", None, None).is_err(),
        "not on Gear Link's page"
    );

    let logo = lights.change("logo", "static", 100, "#ff0000", None, None).unwrap();
    let result = s.write_verified(&fake, &logo, "raikiri-ii", false, false).unwrap();
    assert_eq!(result.status, "ok", "{result:?}");
    assert_eq!(result.after.as_ref().unwrap()["logo"]["color"], json!("#ff0000"));

    let all = lights
        .change("all", "rainbow", 80, "#ffffff", Some("fast"), Some("counter-clockwise"))
        .unwrap();
    let result = s.write_verified(&fake, &all, "raikiri-ii", false, false).unwrap();
    assert_eq!(result.status, "ok", "{result:?}");
    let after = result.after.unwrap();
    for zone in ["left", "right", "logo"] {
        assert_eq!(after[zone]["effect"], json!("rainbow"), "{zone}");
        assert_eq!(after[zone]["speed"], json!("fast"), "{zone}");
    }
    let off = lights.change("right", "off", 100, "#ffffff", None, None).unwrap();
    assert_eq!(
        s.write_verified(&fake, &off, "raikiri-ii", false, false)
            .unwrap()
            .status,
        "ok"
    );
    let writes: Vec<String> = fake
        .sent
        .borrow()
        .iter()
        .filter(|p| p[1] == 0x51)
        .map(|p| hex::format(&p[..13]))
        .collect();
    assert_eq!(
        writes,
        [
            "b0 51 04 03 00 00 64 ff 00 00 00 00 2d",
            "b0 51 04 00 00 03 50 ff ff ff 01 00 14",
            "b0 51 04 02 00 f0 00 00 00 00 00 00 2d",
        ]
    );
    assert_eq!(zones.borrow()[1][0], 0xf0);
}

/// The Raikiri II's vibration motors (Gear Link's `getVibrationLevels` / `setVibrationLevel`, untested): read
/// `12 02 00 00` [4..7] = bottom left, bottom right, top left, top right in %; write `51 03 <motor> 00 <level %>`,
/// one per motor; read back from the same read, the other motors unchanged; saved with `52 01`. Only the command
/// line writes it, so the windows do not mark the controller untested.
/// The controller's device info (Gear Link's getGamepadDeviceInfo, `12 00 00 00`): the active profile 0-based at
/// [10] of the count at [8], 4-byte versions; over the dongle the dongle's at [4..7] and the controller's at
/// [11..14], on the cable the controller's at [4..7]. An untested read alone does not mark the model untested.
#[test]
fn a_gamepad_reads_its_profile_and_firmware() {
    let script = |_: &str, packet: &[u8]| match packet {
        [0xb0, 0x12, 0x00, 0x00, 0x00, ..] => vec![reply(
            Some(0xb0),
            &packet[1..5],
            &[
                (4, 0x08),
                (5, 0x07),
                (6, 0x00),
                (7, 0x01),
                (8, 5),
                (9, 7),
                (10, 1),
                (11, 0x27),
                (12, 0x03),
                (13, 0x32),
                (14, 0x03),
            ],
        )],
        [0xb0, 0x12, 0x04, 0x00, 0x00, ..] => vec![reply(Some(0xb0), &packet[1..5], &[(4, 60), (5, 2), (6, 20)])],
        _ => Vec::new(),
    };
    let s = sessions();
    let dongle = Fake::new(vec![info("raikiri-if4", 0x1c92, 0xff03, 4)], Script(script));
    let k = s.read_settings(&dongle, "raikiri-ii").unwrap();
    let k = k.keyboard().unwrap();
    assert_eq!((k.profile, k.profiles), (Some(2), Some(5)));
    assert_eq!(k.firmware.as_deref(), Some("03.32.03.27"));
    assert_eq!(k.receiver_firmware.as_deref(), Some("01.00.07.08"));
    let cable = Fake::new(vec![info("raikiri-if4", 0x1c91, 0xff03, 4)], Script(script));
    let k = s.read_settings(&cable, "raikiri-ii").unwrap();
    let k = k.keyboard().unwrap();
    assert_eq!(k.connection, "wired");
    assert_eq!(k.firmware.as_deref(), Some("01.00.07.08"));
    assert_eq!(k.receiver_firmware, None);
    assert_eq!(s.window_untested("raikiri-ii"), (Vec::<&str>::new(), None));
}

#[test]
fn a_gamepad_vibration_writes_each_motor_and_reads_all_back() {
    let motors = std::rc::Rc::new(std::cell::RefCell::new([80u8, 80, 60, 60]));
    let state = motors.clone();
    let fake = Fake::new(
        vec![info("raikiri-if4", 0x1c92, 0xff03, 4)],
        Script(move |_: &str, packet: &[u8]| {
            let mut m = state.borrow_mut();
            match packet {
                [0xb0, 0x12, 0x04, 0x00, 0x00, ..] => {
                    vec![reply(Some(0xb0), &packet[1..5], &[(4, 60), (5, 2), (6, 20)])]
                }
                [0xb0, 0x12, 0x02, 0x00, 0x00, ..] => {
                    let fields: Vec<(usize, u8)> = (0..4).map(|i| (4 + i, m[i])).collect();
                    vec![reply(Some(0xb0), &packet[1..5], &fields)]
                }
                [0xb0, 0x51, 0x03, motor @ 0..=3, 0x00, level, ..] => {
                    m[usize::from(*motor)] = *level;
                    vec![reply(Some(0xb0), &packet[1..3], &[])]
                }
                [0xb0, 0x52, 0x01, ..] => vec![reply(Some(0xb0), &packet[1..3], &[])],
                _ => Vec::new(),
            }
        }),
    );
    let s = sessions();
    let settings = s.read_settings(&fake, "raikiri-ii").unwrap();
    assert_eq!(
        json!(settings.keyboard().unwrap().vibration),
        json!({"bottom-left": 80, "bottom-right": 80, "top-left": 60, "top-right": 60})
    );
    // confirmed by #101: no untested step
    assert_eq!(s.window_untested("raikiri-ii"), (Vec::<&str>::new(), None));
    assert!(s.untested_capabilities("raikiri-ii").is_empty());
    let vibration = s
        .allowlist()
        .capabilities("raikiri-ii")
        .unwrap()
        .pad_vibration()
        .unwrap();
    assert_eq!(
        vibration.motors(),
        ["bottom-left", "bottom-right", "top-left", "top-right"]
    );
    assert!(vibration
        .levels("bottom-left=101")
        .and_then(|l| vibration.change(&l))
        .is_err());
    assert!(vibration.levels("left=50").is_err());
    assert!(vibration.levels("all=50,top-left=10").is_err());
    let one = vibration.change(&vibration.levels("bottom-left=50").unwrap()).unwrap();
    let result = s.write_verified(&fake, &one, "raikiri-ii", true, false).unwrap();
    assert_eq!(result.status, "ok", "{result:?}");
    assert!(result.saved);
    assert_eq!(
        result.after,
        Some(json!({"bottom-left": 50, "bottom-right": 80, "top-left": 60, "top-right": 60}))
    );
    let all = vibration.change(&vibration.levels("all=80").unwrap()).unwrap();
    let result = s.write_verified(&fake, &all, "raikiri-ii", false, false).unwrap();
    assert_eq!(result.status, "ok", "{result:?}");
    assert!(!result.saved);
    let writes: Vec<String> = fake
        .sent
        .borrow()
        .iter()
        .filter(|p| p[1] != 0x12)
        .map(|p| hex::format(&p[..6]))
        .collect();
    assert_eq!(
        writes,
        [
            "b0 51 03 00 00 32",
            "b0 52 01 00 00 00",
            "b0 51 03 00 00 50",
            "b0 51 03 01 00 50",
            "b0 51 03 02 00 50",
            "b0 51 03 03 00 50",
        ]
    );
    assert_eq!(*motors.borrow(), [80, 80, 80, 80]);
}

/// A vibration write the controller echoes but does not take: no match, no save.
#[test]
fn a_gamepad_vibration_write_not_taken_is_not_saved() {
    let fake = Fake::new(
        vec![info("raikiri-if4", 0x1c92, 0xff03, 4)],
        Script(move |_: &str, packet: &[u8]| match packet {
            [0xb0, 0x12, 0x04, 0x00, 0x00, ..] => vec![reply(Some(0xb0), &packet[1..5], &[(4, 60), (5, 2), (6, 20)])],
            [0xb0, 0x12, 0x02, 0x00, 0x00, ..] => {
                vec![reply(Some(0xb0), &packet[1..5], &[(4, 80), (5, 80), (6, 80), (7, 80)])]
            }
            [0xb0, 0x51, 0x03, ..] | [0xb0, 0x52, 0x01, ..] => vec![reply(Some(0xb0), &packet[1..3], &[])],
            _ => Vec::new(),
        }),
    );
    let s = sessions();
    let vibration = s
        .allowlist()
        .capabilities("raikiri-ii")
        .unwrap()
        .pad_vibration()
        .unwrap();
    let top = vibration.change(&vibration.levels("top-left=10").unwrap()).unwrap();
    let result = s.write_verified(&fake, &top, "raikiri-ii", true, false).unwrap();
    assert_ne!(result.status, "ok", "{result:?}");
    assert!(!result.saved);
    assert!(fake.sent.borrow().iter().all(|p| p[1..3] != [0x52, 0x01]));
}

#[test]
fn no_access_is_reported_instead_of_not_found() {
    let mut fake = Fake::new(omni_collections(), both());
    fake.denied = vec!["omni-if2".into()];
    let results = sessions().read_batteries(&fake).unwrap();
    let got: Vec<_> = results.iter().map(|b| (b.device.as_str(), b.status.as_str())).collect();
    assert_eq!(got, [(KB, "no-access"), (MS, "no-access")]);
    assert_eq!(results[0].raw, "Permission denied: omni-if2");
    assert!(fake.sent.borrow().is_empty());
    let settings = sessions().read_settings(&fake, MS).unwrap();
    assert_eq!(settings.status(), "no-access");
}

// --- ModelIdentityTests --------------------------------------------------------------------------------------------

/// devices.json plus a second mouse model reached only by cable (pid 1c99).
fn with_test_mouse() -> Sessions {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../devices.json");
    let mut data: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let devices = data["devices"].as_array_mut().unwrap();
    let mut second = devices.iter().find(|d| d["kind"] == "mouse").unwrap().clone();
    second["id"] = json!("test-mouse");
    second["name"] = json!("Test Mouse");
    second["routes"] = json!([{"connection": "wired", "pid": "1c99", "interface": 0, "report_lengths": [65]}]);
    second.as_object_mut().unwrap().remove("firmware_updates"); // the checker wants its own cable pid there
    devices.push(second);
    Sessions::new(Registry::from_value(data).unwrap())
        .unwrap()
        .with_clock(Box::new(NoWait::default()))
}

#[test]
fn two_mice_are_two_devices() {
    let s = with_test_mouse();
    let fake = Fake::new(
        vec![info("omni-if2", OMNI, 0xff00, 2), info("test-if0", 0x1c99, 0xff01, 0)],
        both(),
    );
    let results = s.read_batteries(&fake).unwrap();
    let got: Vec<_> = results
        .iter()
        .map(|b| (b.device.as_str(), b.kind.as_str(), b.connection.as_str(), b.percent))
        .collect();
    assert_eq!(
        got,
        [
            (KB, "keyboard", "omni", Some(90)),
            (MS, "mouse", "omni", Some(12)),
            ("test-mouse", "mouse", "wired", Some(55))
        ]
    );
}

#[test]
fn a_device_without_an_omni_route() {
    let s = with_test_mouse();
    let power = s.allowlist().capabilities("test-mouse").unwrap().power().unwrap();
    let command = power.command(Some(3), 20).unwrap();
    let packet = s.packet(None, &command, 65, true, "test-mouse").unwrap();
    assert_eq!(hex::format(&packet[..2]), "00 51");
    // 03 is the Keris's report ID on the Omni, not this mouse's
    assert!(s.packet(Some(0x03), &command, 64, true, "test-mouse").is_err());
    let change = power.change(Some(3), 20).unwrap();
    let result = s
        .write_verified(&NoTransport, &change, "test-mouse", true, true)
        .unwrap();
    assert_eq!(
        result.sent,
        [
            "00 51 37 00 00 02 00 14 … (wired, 65 bytes)",
            "00 50 03 … (wired, 65 bytes)"
        ]
    );
    assert!(s.target("test-mouse", Connection::Omni).is_none());
    assert_eq!(s.target("test-mouse", Connection::Wired).unwrap().pid, 0x1c99);
}

// --- Bluetooth merge -----------------------------------------------------------------------------------------------

fn battery(device: &str, connection: &str, percent: Option<u8>, status: &str) -> Battery {
    Battery {
        device: device.into(),
        name: device.into(),
        connection: connection.into(),
        percent,
        charging: false,
        status: status.into(),
        low_warning: None,
        raw: String::new(),
        kind: if device == KB { "keyboard" } else { "mouse" }.into(),
    }
}

fn order(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

#[test]
fn best_reading_hid_wins_bluetooth_fills_in() {
    let omni = battery(KB, "omni", Some(70), "ok");
    let ble = battery(KB, "bluetooth", Some(60), "ok");
    assert_eq!(
        best_reading(
            std::slice::from_ref(&omni),
            std::slice::from_ref(&ble),
            &order(&[KB, MS])
        ),
        [omni]
    );

    let asleep = battery(KB, "omni", None, "asleep");
    let mouse = battery(MS, "bluetooth", Some(52), "ok");
    assert_eq!(
        best_reading(
            std::slice::from_ref(&asleep),
            &[mouse.clone(), ble.clone()],
            &order(&[KB, MS])
        ),
        [ble, mouse]
    );
    let no_reply = battery(MS, "bluetooth", None, "no-response");
    assert_eq!(
        best_reading(
            std::slice::from_ref(&asleep),
            std::slice::from_ref(&no_reply),
            &order(&[KB, MS])
        ),
        [asleep, no_reply]
    );
    assert_eq!(best_reading(&[], &[], &order(&[KB, MS])), []);
}

#[test]
fn best_reading_keeps_two_mice_apart() {
    let hid = [
        battery(MS, "omni", None, "asleep"),
        battery("test-mouse", "wired", Some(40), "ok"),
    ];
    let ble = [battery(MS, "bluetooth", Some(70), "ok")];
    let merged = best_reading(&hid, &ble, &order(&[KB, MS, "test-mouse"]));
    let got: Vec<_> = merged
        .iter()
        .map(|b| (b.device.as_str(), b.connection.as_str(), b.percent))
        .collect();
    assert_eq!(got, [(MS, "bluetooth", Some(70)), ("test-mouse", "wired", Some(40))]);
}

#[test]
fn read_all_asks_bluetooth_only_for_a_missing_device() {
    let s = sessions();
    let calls = RefCell::new(0);
    let ble = || {
        *calls.borrow_mut() += 1;
        vec![battery(KB, "bluetooth", Some(58), "ok")]
    };
    let nothing = Fake::new(Vec::new(), both());
    let results = s.read_all(&nothing, Some(&ble)).unwrap();
    let got: Vec<_> = results
        .iter()
        .map(|b| (b.device.as_str(), b.connection.as_str(), b.percent))
        .collect();
    assert_eq!(got, [(KB, "bluetooth", Some(58))]);
    assert_eq!(*calls.borrow(), 1);

    // the Harpe II Ace (also a Bluetooth route) answers on its SpeedNova 8K, numbered like the Omni
    let mut collections = omni_collections();
    collections.push(info("speednova-if2", 0x1ad0, 0xff01, 2));
    let everything = Fake::new(collections, both());
    let results = s.read_all(&everything, Some(&ble)).unwrap();
    let got: Vec<_> = results
        .iter()
        .map(|b| (b.device.as_str(), b.connection.as_str()))
        .collect();
    assert_eq!(got, [(KB, "omni"), (MS, "omni"), ("harpe-ii-ace", "dongle")]);
    assert_eq!(*calls.borrow(), 1); // every model with a Bluetooth route has an HID value: Bluetooth not asked

    // one of them without an HID value: Bluetooth is asked
    assert_eq!(
        s.read_all(&Fake::new(omni_collections(), both()), Some(&ble))
            .unwrap()
            .len(),
        2
    );
    assert_eq!(*calls.borrow(), 2);
}

// --- ReadMouseSettingsTests ----------------------------------------------------------------------------------------

#[test]
fn reads_current_profile_only_with_get_requests() {
    let fake = Fake::omni(Script(|_: &str, packet: &[u8]| {
        let cmd = &packet[1..];
        let r = |c: &[u8], fields: &[(usize, u8)]| vec![reply(Some(0x03), c, fields)];
        match cmd[..3] {
            [0x12, 0x07, _] => r(&cmd[..2], &[(4, 80), (5, 2), (6, 20)]),
            [0x12, 0x00, _] => r(&cmd[..2], &[(10, 0), (11, 2)]),
            [0x12, 0x04, 0x00] => r(&cmd[..3], &[(4, 7), (12, 3)]),
            [0x12, 0x03, 0x01] => r(&cmd[..3], &[(4, 2), (5, 100)]),
            _ => Vec::new(),
        }
    }));
    let s = sessions();
    let settings = s.read_settings(&fake, MS).unwrap();
    let m = mouse_settings(&settings);
    assert_eq!(
        (
            m.status.as_str(),
            m.connection.as_str(),
            m.profile,
            m.dpi_stage,
            m.dpi[0],
            m.polling_hz
        ),
        ("ok", "omni", Some(1), Some(2), Some(400), Some(1000))
    );
    assert_eq!(m.leds["wheel"].mode, "color-cycle");
    assert_eq!(m.raw["led_logo"], "no-response"); // a missing reply is kept, not fatal
    let sent = fake.sent.borrow();
    assert!(sent.iter().all(|p| p[0] == 0x03 && p[1] == 0x12));
    assert_eq!(sent.len(), s.registry().by_id(MS).unwrap().reads(true).len());
}

#[test]
fn asleep_mouse_sends_nothing_else() {
    let fake = Fake::omni(Keris {
        awake: false,
        ..Default::default()
    });
    let settings = sessions().read_settings(&fake, MS).unwrap();
    assert_eq!(settings.status(), "asleep");
    assert_eq!(fake.sent.borrow().len(), 1); // only the battery query
}

// --- two receivers -------------------------------------------------------------------------------------------------

/// The Keris ships with its own Omni: two receivers, the unused one answers ff aa. Asleep ends that receiver, not
/// the search.
#[test]
fn asleep_on_one_receiver_does_not_end_the_search() {
    let keris = RefCell::new(Keris::default());
    let fake = Fake::new(
        vec![info("unused", OMNI, 0xff00, 2), info("used", OMNI, 0xff00, 2)],
        Script(|path: &str, packet: &[u8]| {
            if path == "unused" {
                vec![ffaa(packet[0])]
            } else if packet[0] == 0x03 {
                keris.borrow_mut().answer(path, packet)
            } else {
                vec![kb_reply(90, 0, Some(2))]
            }
        }),
    );
    let s = sessions();
    let results = s.read_batteries(&fake).unwrap();
    let got: Vec<_> = results.iter().map(|b| (b.device.as_str(), b.percent)).collect();
    assert_eq!(got, [(KB, Some(90)), (MS, Some(80))]);

    let settings = s.read_settings(&fake, MS).unwrap();
    assert_eq!(
        (settings.status(), mouse_settings(&settings).polling_hz),
        ("ok", Some(1000))
    );

    let caps = s.allowlist().capabilities(MS).unwrap();
    let change = caps.sensor().unwrap().snapping_change(true).unwrap();
    let result = s.write_verified(&fake, &change, MS, false, false).unwrap();
    assert_eq!(
        (result.status.as_str(), result.after),
        ("ok", Some(json!({"angle_snapping": true})))
    );
    assert_eq!(keris.borrow().snap, 1);
}

// --- own dongles --------------------------------------------------------------------------------------------------

/// A mouse on its own dongle (Spatha X, 1979): unnumbered like the cable, tried before the cable. With the mouse on
/// the cable the dongle answers `ff aa`, and the cable's value counts.
#[test]
fn own_dongle_before_the_cable() {
    const SPATHA: &str = "spatha-x";
    let s = sessions();
    assert_eq!(target(&s, SPATHA, Connection::Dongle).pid, 0x1979);
    assert_eq!(target(&s, SPATHA, Connection::Dongle).report_id, None);
    let order: Vec<Connection> = s
        .targets()
        .iter()
        .filter(|t| t.device == SPATHA)
        .map(|t| t.connection)
        .collect();
    assert_eq!(order, [Connection::Dongle, Connection::Wired]);

    let on_dongle = Fake::new(
        vec![info("dongle", 0x1979, 0xff01, 0)],
        Script(|_: &str, packet: &[u8]| {
            assert_eq!(packet[0], 0x00, "unnumbered on the dongle");
            vec![mouse_reply(70, 0, None)]
        }),
    );
    let b = s.read_batteries(&on_dongle).unwrap();
    let spatha = b.iter().find(|b| b.device == SPATHA).unwrap();
    assert_eq!((spatha.connection.as_str(), spatha.percent), ("dongle", Some(70)));

    let on_cable = Fake::new(
        vec![info("dongle", 0x1979, 0xff01, 0), info("cable", 0x1977, 0xff01, 0)],
        Script(|path: &str, _: &[u8]| match path {
            "dongle" => vec![reply(None, &[0xff, 0xaa], &[])],
            _ => vec![mouse_reply(55, 1, None)],
        }),
    );
    let b = s.read_batteries(&on_cable).unwrap();
    let spatha = b.iter().find(|b| b.device == SPATHA).unwrap();
    assert_eq!(
        (spatha.connection.as_str(), spatha.percent, spatha.charging),
        ("wired", Some(55), true)
    );
}

/// The Omni on Windows: one path per collection, each taking its own report ID only. The refusals of the others, tried
/// before (mouse) or after (keyboard) the right one, do not hide that the device is asleep.
#[test]
fn asleep_wins_over_collections_that_refuse_the_report() {
    let mut fake = Fake::new(
        vec![
            info("col1", OMNI, 0xff00, 2),
            info("col2", OMNI, 0xff01, 2),
            info("col3", OMNI, 0xff02, 2),
        ],
        Script(|_: &str, packet: &[u8]| vec![ffaa(packet[0])]),
    );
    fake.collections = true;
    let s = sessions();
    let batteries = s.read_batteries(&fake).unwrap();
    let got: Vec<_> = batteries
        .iter()
        .map(|b| (b.device.as_str(), b.status.as_str()))
        .collect();
    assert_eq!(got, [(KB, "asleep"), (MS, "asleep")]);
    for device in [KB, MS] {
        assert_eq!(s.read_settings(&fake, device).unwrap().status(), "asleep", "{device}");
    }
    let caps = |device: &str| s.allowlist().capabilities(device).unwrap();
    let sleep = caps(KB).kb_sleep().unwrap().change(Some(3)).unwrap();
    let snapping = caps(MS).sensor().unwrap().snapping_change(true).unwrap();
    for (device, change) in [(KB, sleep), (MS, snapping)] {
        let result = s.write_verified(&fake, &change, device, true, false).unwrap();
        assert_eq!(result.status, "asleep", "{device}");
    }
    assert!(fake.sent.borrow().iter().all(|p| p[1] == 0x12)); // reads only

    // refused everywhere is still an error
    fake.infos.truncate(1);
    assert!(s.read_batteries(&fake).unwrap().iter().all(|b| b.status == "error"));
    assert_eq!(s.read_settings(&fake, MS).unwrap().status(), "error");
}

#[test]
fn asleep_everywhere_stays_asleep() {
    let fake = Fake::new(
        vec![info("a", OMNI, 0xff00, 2), info("b", OMNI, 0xff00, 2)],
        Script(|_: &str, packet: &[u8]| vec![ffaa(packet[0])]),
    );
    let s = sessions();
    let results = s.read_batteries(&fake).unwrap();
    assert!(results.iter().all(|b| b.status == "asleep"));
    let change = s
        .allowlist()
        .capabilities(MS)
        .unwrap()
        .sensor()
        .unwrap()
        .snapping_change(true)
        .unwrap();
    let result = s.write_verified(&fake, &change, MS, false, false).unwrap();
    assert_eq!(result.status, "asleep");
    assert_eq!(result.message, format!("{MS} not awake: nothing written"));
    assert!(fake.sent.borrow().iter().all(|p| p[1] == 0x12));
}

// --- mouse writes --------------------------------------------------------------------------------------------------

fn mouse_caps(s: &Sessions) -> &squire_core::capabilities::DeviceCapabilities {
    s.allowlist().capabilities(MS).unwrap()
}

fn led_change(s: &Sessions) -> squire_core::capabilities::Change {
    let leds = mouse_caps(s).led_zones().unwrap();
    leds.change("logo", "static", 100, "#ff0000").unwrap()
}

#[test]
fn led_write_then_read_back() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let result = s.write_verified(&fake, &led_change(&s), MS, false, false).unwrap();
    assert_eq!(result.status, "ok");
    assert_eq!(
        result.before,
        Some(json!({"mode": "color-cycle", "brightness": 50, "color": "#ff0000"}))
    );
    assert_eq!(
        result.after,
        Some(json!({"mode": "static", "brightness": 100, "color": "#ff0000"}))
    );
    assert!(!result.saved);
    // battery (awake?), read before, the write, read back: and no save without asking
    assert_eq!(fake.sent(1, 3), ["12 07", "12 03", "51 28", "12 03"]);
    assert_eq!(result.sent, ["03 51 28 00 00 00 64 ff 00 00 00 00 00"]);
}

#[test]
fn led_save_only_when_asked() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let result = s.write_verified(&fake, &led_change(&s), MS, true, false).unwrap();
    assert!(result.saved);
    assert_eq!(fake.sent(1, 3).last().unwrap(), "50 03");
    assert_eq!(result.sent.last().unwrap(), "03 50 03");
}

#[test]
fn unconfirmed_save_is_not_reported_as_saved() {
    for (save, reason) in [(SaveReply::FfAa, "it answered ff aa"), (SaveReply::Silence, "no reply")] {
        let s = sessions();
        let fake = Fake::omni(Keris {
            save,
            ..Default::default()
        });
        let result = s.write_verified(&fake, &led_change(&s), MS, true, false).unwrap();
        assert_eq!(result.status, "ok");
        assert!(!result.saved);
        assert_eq!(
            result.message,
            format!("written, but the save (50 03) was not confirmed: {reason}")
        );
    }
}

#[test]
fn asleep_mouse_gets_no_write() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        awake: false,
        ..Default::default()
    });
    let result = s.write_verified(&fake, &led_change(&s), MS, true, false).unwrap();
    assert_eq!(result.status, "asleep");
    assert_eq!(fake.sent(1, 3), ["12 07"]);
}

#[test]
fn led_mismatch_is_reported_and_not_saved() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        stubborn: vec![[0x51, 0x28]],
        ..Default::default()
    });
    let result = s.write_verified(&fake, &led_change(&s), MS, true, false).unwrap();
    assert_eq!(result.status, "mismatch");
    assert!(!result.saved);
    assert!(!fake.sent(1, 3).contains(&"50 03".to_owned()));
}

#[test]
fn power_write_reads_back_and_saves() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let power = mouse_caps(&s).power().unwrap();
    let result = s
        .write_verified(&fake, &power.change(Some(10), 30).unwrap(), MS, true, false)
        .unwrap();
    assert_eq!(result.status, "ok");
    assert_eq!(result.before, Some(json!({"power_off_minutes": 3, "low_warning": 20})));
    assert_eq!(result.after, Some(json!({"power_off_minutes": 10, "low_warning": 30})));
    assert!(result.saved);
    assert_eq!(fake.sent(1, 3), ["12 07", "12 07", "51 37", "12 07", "50 03"]);
    let never = s
        .write_verified(&fake, &power.change(None, 30).unwrap(), MS, false, false)
        .unwrap();
    assert_eq!(never.after.unwrap()["power_off_minutes"], Value::Null);
}

#[test]
fn angle_writes_read_back() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let sensor = mouse_caps(&s).sensor().unwrap();
    let result = s
        .write_verified(&fake, &sensor.snapping_change(true).unwrap(), MS, false, false)
        .unwrap();
    assert_eq!(result.after, Some(json!({"angle_snapping": true})));
    let result = s
        .write_verified(&fake, &sensor.tuning_change(-15).unwrap(), MS, false, false)
        .unwrap();
    assert_eq!(
        (result.status.as_str(), result.before, result.after),
        (
            "ok",
            Some(json!({"angle_tuning": 0})),
            Some(json!({"angle_tuning": -15}))
        )
    );
    assert!(!fake.sent(1, 3).contains(&"50 03".to_owned())); // no save without asking
}

#[test]
fn polling_write() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let change = mouse_caps(&s).polling().unwrap().change(500).unwrap();
    let result = s.write_verified(&fake, &change, MS, true, false).unwrap();
    assert_eq!(
        (result.status.as_str(), result.before, result.after, result.saved),
        (
            "ok",
            Some(json!({"polling_hz": 1000})),
            Some(json!({"polling_hz": 500})),
            true
        )
    );
    assert_eq!(fake.device.borrow().poll, 0x62);
    assert_eq!(fake.sent(1, 3), ["12 07", "12 04", "51 31", "12 04", "50 03"]);
}

#[test]
fn power_mismatch_is_not_saved() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        stubborn: vec![[0x51, 0x37]],
        ..Default::default()
    });
    let change = mouse_caps(&s).power().unwrap().change(Some(5), 20).unwrap();
    let result = s.write_verified(&fake, &change, MS, true, false).unwrap();
    assert_eq!(result.status, "mismatch");
    assert!(!fake.sent(1, 3).contains(&"50 03".to_owned()));
}

#[test]
fn asleep_mouse_gets_no_sensor_write() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        awake: false,
        ..Default::default()
    });
    let change = mouse_caps(&s).sensor().unwrap().snapping_change(true).unwrap();
    assert_eq!(
        s.write_verified(&fake, &change, MS, true, false).unwrap().status,
        "asleep"
    );
    assert_eq!(fake.sent(1, 3), ["12 07"]);
}

// --- LiftoffWriteTests ---------------------------------------------------------------------------------------------

#[test]
fn liftoff_write_keeps_the_surface_reads_back_and_saves() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        surface: 0x0b,
        params: [0x1a, 0x32, 0x20],
        ..Default::default()
    });
    let change = mouse_caps(&s).surface().unwrap().liftoff_change("high").unwrap();
    let result = s.write_verified(&fake, &change, MS, true, false).unwrap();
    assert_eq!(result.status, "ok");
    assert_eq!(
        result.before,
        Some(json!({"liftoff": "low", "surface_id": 11, "surface_params": "1a 32 20"}))
    );
    assert_eq!(
        result.after,
        Some(json!({"liftoff": "high", "surface_id": 11, "surface_params": "1a 32 20"}))
    );
    assert!(result.saved);
    assert_eq!(fake.sent(1, 3), ["12 07", "12 06", "51 35", "12 06", "50 03"]);
    assert_eq!(
        hex::format(&fake.sent.borrow()[2][..11]),
        "03 51 35 00 00 0b 01 00 1a 32 20"
    );
}

#[test]
fn liftoff_without_a_surface() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        surface: 0xff,
        params: [0, 0, 0],
        ..Default::default()
    });
    let change = mouse_caps(&s).surface().unwrap().liftoff_change("high").unwrap();
    let result = s.write_verified(&fake, &change, MS, false, false).unwrap();
    let after = result.after.unwrap();
    assert_eq!(
        (result.status.as_str(), &after["surface_id"], &after["liftoff"]),
        ("ok", &json!(255), &json!("high"))
    );
    assert_eq!(hex::format(&fake.sent.borrow()[2][..7]), "03 51 35 ff 00 ff 01");
}

#[test]
fn lost_surface_is_a_mismatch_and_not_saved() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        keep_surface: false,
        ..Default::default()
    });
    let change = mouse_caps(&s).surface().unwrap().liftoff_change("high").unwrap();
    let result = s.write_verified(&fake, &change, MS, true, false).unwrap();
    assert_eq!(result.status, "mismatch");
    assert!(!fake.sent(1, 3).contains(&"50 03".to_owned()));
}

#[test]
fn unknown_surface_sends_no_write() {
    let s = sessions();
    let surface = mouse_caps(&s).surface().unwrap();
    for change in [
        surface.liftoff_change("high").unwrap(),
        surface.surface_change(0x01).unwrap(),
    ] {
        let fake = Fake::omni(Keris {
            surface: 0x02, // could be a custom calibration
            ..Default::default()
        });
        assert!(s.write_verified(&fake, &change, MS, false, false).is_err());
        assert_eq!(fake.sent(1, 3), ["12 07", "12 06"]);
    }
}

#[test]
fn surface_keeps_the_liftoff() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        lift: 1, // ROG Sheath, lift-off high
        ..Default::default()
    });
    let surface = mouse_caps(&s).surface().unwrap();
    let result = s
        .write_verified(&fake, &surface.surface_change(0x14).unwrap(), MS, true, false)
        .unwrap();
    assert_eq!(result.status, "ok");
    assert_eq!(
        result.after,
        Some(json!({"liftoff": "high", "surface_id": 20, "surface_params": "37 2b 0e"}))
    );
    assert_eq!(
        hex::format(&fake.sent.borrow()[2][..11]),
        "03 51 35 00 00 14 01 00 37 2b 0e"
    );
    assert!(result.saved);
    let result = s
        .write_verified(&fake, &surface.surface_change(0xff).unwrap(), MS, false, false)
        .unwrap();
    assert_eq!(
        result.after,
        Some(json!({"liftoff": "high", "surface_id": 255, "surface_params": null}))
    );
}

#[test]
fn built_dry_run_reads_but_writes_nothing() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let change = mouse_caps(&s).surface().unwrap().liftoff_change("high").unwrap();
    let result = s.write_verified(&fake, &change, MS, true, true).unwrap();
    assert_eq!(result.status, "dry-run");
    assert_eq!(fake.sent(1, 3), ["12 07", "12 06"]);
    assert!(
        result.sent[0].starts_with("03 51 35 00 00 01 01 00 1c 34 16"),
        "{:?}",
        result.sent
    );
    assert!(result.sent[1].starts_with("03 50 03"));
}

// --- DpiWriteTests -------------------------------------------------------------------------------------------------

#[test]
fn dpi_keeps_the_stage_colour() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let change = mouse_caps(&s).dpi().unwrap().change(3, 700, None).unwrap();
    let result = s.write_verified(&fake, &change, MS, true, false).unwrap();
    assert_eq!(result.status, "ok");
    assert_eq!(result.before, Some(json!({"dpi_xy": [650, 650], "color": "#000000"})));
    assert_eq!(result.after, Some(json!({"dpi_xy": [700, 700], "color": "#000000"})));
    assert_eq!(
        hex::format(&fake.sent.borrow()[3][..10]),
        "03 51 31 02 00 0d 00 00 00 00"
    );
    assert_eq!(
        fake.sent(1, 4),
        ["12 07 00", "12 04 02", "12 04 03", "51 31 02", "12 04 02", "12 04 03", "50 03 00"]
    );
    assert!(result.saved);
}

#[test]
fn dpi_with_a_new_colour() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let change = mouse_caps(&s).dpi().unwrap().change(1, 1600, Some("3D8BFF")).unwrap();
    let result = s.write_verified(&fake, &change, MS, false, false).unwrap();
    assert_eq!(
        (result.status.as_str(), result.after),
        ("ok", Some(json!({"dpi_xy": [1600, 1600], "color": "#3d8bff"})))
    );
    assert_eq!(fake.device.borrow().colors[0], [0x3d, 0x8b, 0xff]);
}

/// A mouse with one DPI value per stage and no stage colours (Gladius III Wireless, on the cable): the stage is read
/// from `12 04 00`, written without a colour and read back from there.
#[test]
fn dpi_without_colours_on_the_cable() {
    const GLADIUS: &str = "gladius-iii-wireless";
    let s = sessions();
    s.accept_untested(GLADIUS);
    let mut dpi = [7u16, 15, 31, 63]; // 400, 800, 1600, 3200
    let fake = Fake::new(
        vec![info("cable", 0x197d, 0xff01, 0)],
        Script(move |_: &str, packet: &[u8]| {
            assert_eq!(packet[0], 0x00, "unnumbered on the cable");
            let cmd = &packet[1..];
            let r = |command: &[u8], fields: &[(usize, u8)]| vec![reply(None, command, fields)];
            match cmd[..3] {
                [0x12, 0x07, _] => r(&cmd[..2], &[(4, 60)]),
                [0x12, 0x04, 0x00] => {
                    let fields: Vec<(usize, u8)> = dpi
                        .iter()
                        .flat_map(|v| v.to_le_bytes())
                        .enumerate()
                        .map(|(i, b)| (4 + i, b))
                        .collect();
                    r(&cmd[..3], &fields)
                }
                [0x51, 0x31, stage] if stage < 4 => {
                    assert!(cmd[6..].iter().all(|b| *b == 0), "no colour sent");
                    dpi[usize::from(stage)] = u16::from_le_bytes([cmd[4], cmd[5]]);
                    r(&cmd[..2], &[])
                }
                [0x50, 0x03, _] => r(&cmd[..2], &[]),
                _ => Vec::new(),
            }
        }),
    );
    let caps = s.allowlist().capabilities(GLADIUS).unwrap();
    let change = caps.dpi().unwrap().change(2, 1000, None).unwrap();
    let result = s.write_verified(&fake, &change, GLADIUS, true, false).unwrap();
    assert_eq!(result.status, "ok");
    assert_eq!(result.before, Some(json!({"dpi_xy": [800, 800], "color": null})));
    assert_eq!(result.after, Some(json!({"dpi_xy": [1000, 1000], "color": null})));
    assert_eq!(
        fake.sent(1, 4),
        ["12 07 00", "12 04 00", "51 31 01", "12 04 00", "50 03 00"]
    );
    assert_eq!(hex::format(&fake.sent.borrow()[2][1..7]), "51 31 01 00 13 00");
    assert!(result.saved);
}

#[test]
fn separate_x_y_is_not_overwritten() {
    let s = sessions();
    let fake = Fake::omni(Keris {
        xy: [[400, 400], [800, 1200], [650, 650], [3200, 3200]],
        ..Default::default()
    });
    let change = mouse_caps(&s).dpi().unwrap().change(2, 900, None).unwrap();
    assert!(s.write_verified(&fake, &change, MS, false, false).is_err());
    assert!(!fake.sent(1, 3).contains(&"51 31".to_owned()));
}

#[test]
fn active_stage_and_count() {
    let s = sessions();
    let fake = Fake::omni(Keris::default());
    let dpi = mouse_caps(&s).dpi().unwrap();
    let write = |change| s.write_verified(&fake, &change, MS, false, false);
    assert_eq!(
        write(dpi.active_stage_change(2).unwrap()).unwrap().after,
        Some(json!({"dpi_stage": 2, "dpi_stage_count": 4}))
    );
    assert_eq!(
        write(dpi.stage_count_change(3).unwrap()).unwrap().after,
        Some(json!({"dpi_stage": 2, "dpi_stage_count": 3}))
    );
    assert!(write(dpi.active_stage_change(4).unwrap()).is_err()); // stage 4 is not on the button any more
    write(dpi.active_stage_change(3).unwrap()).unwrap();
    assert!(write(dpi.stage_count_change(2).unwrap()).is_err()); // fewer stages than the active one
    let keris = fake.device.borrow();
    assert_eq!((keris.stage, keris.count), (3, 3));
}

// --- KeyboardDirectTests -------------------------------------------------------------------------------------------

#[test]
fn each_per_key_packet_waits_for_its_acknowledgement() {
    let s = sessions();
    let kb = target(&s, KB, Connection::Omni);
    let command = hex::parse("c0 81 01 00 01 ff 00 00").unwrap();
    let ack = reply(Some(0x02), &[0xc0, 0x82, 0x01, 0x00], &[]);
    let ex = s.exchange(&mut Scripted::new(vec![ack]), &kb, &command, true).unwrap();
    assert_eq!(ex.status, Status::Ok);
    let echo_only = reply(Some(0x02), &[0xc0, 0x81, 0x01, 0x00], &[]);
    let ex = s
        .exchange(&mut Scripted::new(vec![echo_only]), &kb, &command, true)
        .unwrap();
    assert_eq!(ex.status, Status::NoResponse);
}

#[test]
fn per_key_dry_run_sends_nothing() {
    let s = sessions();
    let per_key = s.allowlist().capabilities(KB).unwrap().per_key().unwrap();
    let change = per_key.change(&per_key.keys_value("01=ff0000").unwrap());
    let result = s.write_verified(&NoTransport, &change, KB, false, true).unwrap();
    assert_eq!(result.status, "dry-run");
    assert_eq!(
        result.sent,
        [
            "02 c0 81 01 00 01 ff 00 00 … (Omni, 64 bytes)",
            "00 c0 81 01 00 01 ff 00 00 … (wired, 65 bytes)"
        ]
    );
}

// --- KeyboardWriteTests --------------------------------------------------------------------------------------------

fn kb_caps(s: &Sessions) -> &squire_core::capabilities::DeviceCapabilities {
    s.allowlist().capabilities(KB).unwrap()
}

fn light(s: &Sessions, effect: &str, brightness: i64, options: LightingOptions) -> squire_core::capabilities::Change {
    let lighting = kb_caps(s).kb_lighting().unwrap();
    lighting
        .change(&lighting.value(effect, brightness, &options).unwrap())
        .unwrap()
}

#[test]
fn sleep_write_read_back_and_save() {
    let s = sessions();
    let fake = Fake::omni(Falchion::default());
    let change = kb_caps(&s).kb_sleep().unwrap().change(Some(5)).unwrap();
    let result = s.write_verified(&fake, &change, KB, true, false).unwrap();
    assert_eq!((result.status.as_str(), result.saved), ("ok", true));
    assert_eq!(
        (result.before, result.after),
        (Some(json!({"sleep_minutes": 3})), Some(json!({"sleep_minutes": 5})))
    );
    assert_eq!(fake.sent(1, 3), ["12 01", "12 01", "51 38", "12 01", "50 55"]);
    assert_eq!(hex::format(&fake.sent.borrow()[2][..6]), "02 51 38 00 00 03");
}

#[test]
fn warning_without_save() {
    let s = sessions();
    let fake = Fake::omni(Falchion::default());
    let change = kb_caps(&s).kb_warning().unwrap().change(10).unwrap();
    let result = s.write_verified(&fake, &change, KB, false, false).unwrap();
    assert_eq!(
        (result.status.as_str(), result.saved, fake.device.borrow().warn),
        ("ok", false, 10)
    );
    assert!(!fake.sent(1, 3).contains(&"50 55".to_owned()));
}

#[test]
fn light_checks_the_effect() {
    let s = sessions();
    let fake = Fake::omni(Falchion::default());
    let options = LightingOptions {
        color: Some("#ff0000".into()),
        ..Default::default()
    };
    let result = s
        .write_verified(&fake, &light(&s, "static", 100, options), KB, false, false)
        .unwrap();
    assert_eq!(result.status, "ok");
    assert_eq!(
        (result.before, result.after),
        (
            Some(json!({"light_mode": "reactive", "profile": 1})),
            Some(json!({"light_mode": "static", "profile": 1}))
        )
    );
    assert_eq!(fake.sent(1, 3), ["12 01", "12 00", "51 2c", "12 00"]);
}

#[test]
fn gradient_is_sent_in_three_chunks_then_read_back_once() {
    let s = sessions();
    let fake = Fake::omni(Falchion::default());
    let options = LightingOptions {
        gradient: Some("sunset".into()),
        direction: Some("right-to-left".into()),
        ..Default::default()
    };
    let result = s
        .write_verified(&fake, &light(&s, "rainbow", 50, options), KB, true, false)
        .unwrap();
    assert_eq!(
        (result.status.as_str(), result.saved, fake.device.borrow().effect),
        ("ok", true, 0x04)
    );
    assert_eq!(
        fake.sent(1, 5),
        [
            "12 01 00 00",
            "12 00 00 00",
            "51 2c 04 02",
            "51 2c 04 01",
            "51 2c 04 00",
            "12 00 00 00",
            "50 55 00 00"
        ]
    );
}

#[test]
fn a_refused_chunk_stops_before_the_rest_also_after_one_repeat() {
    let clock = NoWait::default();
    let s = sessions().with_clock(Box::new(clock.clone()));
    let fake = Fake::omni(Falchion {
        refuse_chunk: Some(0x02),
        ..Default::default()
    });
    let result = s
        .write_verified(
            &fake,
            &light(&s, "ripple", 50, LightingOptions::default()),
            KB,
            true,
            false,
        )
        .unwrap();
    assert_eq!((result.status.as_str(), result.saved), ("error", false));
    let once = ["12 01 00 00", "12 00 00 00", "51 2c 05 02"];
    assert_eq!(fake.sent(1, 5), [once, once].concat()); // repeated in full once, then given up
    assert_eq!(
        result.message,
        "chunk 51 2c 05 02: refused (ff aa), also after one repeat; nothing saved"
    );
    assert_eq!(result.sent.len(), 2); // both tries are listed
    assert_eq!(*clock.0.lock().unwrap(), [CHUNK_REPEAT_PAUSE]);
}

#[test]
fn a_refused_last_chunk_is_repeated_in_full_once() {
    let s = sessions();
    let fake = Fake::omni(Falchion {
        refuse_chunk: Some(0x00),
        refusals: 1,
        ..Default::default()
    });
    let result = s
        .write_verified(
            &fake,
            &light(&s, "rainbow", 100, LightingOptions::default()),
            KB,
            true,
            false,
        )
        .unwrap();
    assert_eq!((result.status.as_str(), result.saved), ("ok", true));
    let shown: Vec<String> = fake
        .sent
        .borrow()
        .iter()
        .map(|p| hex::format(if p[1] == 0x12 { &p[1..3] } else { &p[1..5] }))
        .collect();
    let once = ["12 01", "12 00", "51 2c 04 02", "51 2c 04 01", "51 2c 04 00"];
    assert_eq!(shown, [&once[..], &once[..], &["12 00", "50 55 00 00"]].concat()); // saved once, after the repeat
    assert_eq!(fake.device.borrow().effect, 0x04);
}

#[test]
fn per_key_colours_are_not_repeated() {
    let s = sessions();
    let fake = Fake::omni(Falchion::default());
    let per_key = kb_caps(&s).per_key().unwrap();
    let change = per_key.change(&per_key.keys_value("all=ff0000").unwrap());
    let result = s.write_verified(&fake, &change, KB, false, false).unwrap();
    assert_eq!(result.status, "error");
    assert_eq!(fake.sent(1, 3).iter().filter(|c| *c == "c0 81").count(), 1); // stopped at the first, no repeat
    assert!(!result.message.contains("repeat"), "{}", result.message);
}

#[test]
fn a_single_packet_is_not_repeated() {
    let s = sessions();
    let fake = Fake::omni(Falchion {
        refuse_chunk: Some(0x00), // static: 51 2c 00 00 ...
        ..Default::default()
    });
    let options = LightingOptions {
        color: Some("#00ff00".into()),
        ..Default::default()
    };
    let result = s
        .write_verified(&fake, &light(&s, "static", 50, options), KB, true, false)
        .unwrap();
    assert_eq!(result.status, "mismatch"); // one packet: ff aa is provisional, the read-back decides
    assert_eq!(fake.sent(1, 3).iter().filter(|c| *c == "51 2c").count(), 1);
}

#[test]
fn keyboard_mismatch_is_never_saved() {
    let s = sessions();
    let fake = Fake::omni(Falchion {
        keep: false,
        ..Default::default()
    });
    let change = kb_caps(&s).kb_sleep().unwrap().change(Some(5)).unwrap();
    let result = s.write_verified(&fake, &change, KB, true, false).unwrap();
    assert_eq!((result.status.as_str(), result.saved), ("mismatch", false));
    assert!(!fake.sent(1, 3).contains(&"50 55".to_owned()));
}

#[test]
fn keyboard_unconfirmed_save_is_not_saved() {
    let s = sessions();
    let fake = Fake::omni(Falchion {
        save_echo: false,
        ..Default::default()
    });
    let change = kb_caps(&s).kb_sleep().unwrap().change(Some(5)).unwrap();
    let result = s.write_verified(&fake, &change, KB, true, false).unwrap();
    assert!(!result.saved);
    assert!(result.message.contains("50 55"), "{}", result.message);
}

#[test]
fn asleep_keyboard_writes_nothing() {
    let s = sessions();
    let fake = Fake::omni(Falchion {
        awake: false,
        ..Default::default()
    });
    let options = LightingOptions {
        color: Some("#ff0000".into()),
        ..Default::default()
    };
    let result = s
        .write_verified(&fake, &light(&s, "static", 100, options), KB, false, false)
        .unwrap();
    assert_eq!(result.status, "asleep");
    assert_eq!(fake.sent(1, 3), ["12 01"]);
}

#[test]
fn keyboard_dry_run_touches_no_device() {
    let s = sessions();
    let change = kb_caps(&s).kb_sleep().unwrap().change(None).unwrap();
    let result = s.write_verified(&NoTransport, &change, KB, true, true).unwrap();
    assert_eq!(
        result.sent,
        [
            "02 51 38 00 00 ff … (Omni, 64 bytes)",
            "00 51 38 00 00 ff … (wired, 65 bytes)",
            "02 50 55 … (Omni, 64 bytes)",
            "00 50 55 … (wired, 65 bytes)"
        ]
    );
}

#[test]
fn mouse_command_is_refused_on_the_keyboard_path() {
    let s = sessions();
    let fake = Fake::omni(Falchion::default());
    let fixed = mouse_caps(&s).power().unwrap().change(Some(5), 20).unwrap();
    let error = s.write_verified(&fake, &fixed, KB, false, false).err().unwrap();
    assert_eq!(
        error.to_string(),
        "not on the falchion-rx-lp write allowlist: 51 37 00 00 03 00 14"
    );
    let built = mouse_caps(&s).surface().unwrap().liftoff_change("high").unwrap();
    assert!(s.write_verified(&fake, &built, KB, false, false).is_err());
    assert!(!fake.sent(1, 3).iter().any(|c| c.starts_with("51")));
}

// --- batteries without a device ---------------------------------------------------------------------------------

/// protocol.json's capture of the owner's Omni pair list (Falchion 1b06 on 02, Keris 1c0e on 03).
fn pair_list_capture() -> Vec<u8> {
    hex::parse(protocol_json()["receiver"]["pair_list"][0]["reply"].as_str().unwrap()).unwrap()
}

fn protocol_json() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../protocol.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every battery vector of protocol.json reads as its `expect` from the reply alone (`--demo`).
#[test]
fn battery_from_a_captured_reply() {
    let s = sessions();
    let p = protocol_json();
    let vectors = p["vectors"].as_array().unwrap();
    assert!(vectors.len() >= 6);
    for v in vectors {
        let device = if v["device"] == "keyboard" { KB } else { MS };
        let connection = if v["connection"] == "wired" {
            Connection::Wired
        } else {
            Connection::Omni
        };
        let reply = hex::parse(v["reply"].as_str().unwrap()).unwrap();
        let b = s.battery_from_reply(device, connection, &reply).unwrap();
        let expect = &v["expect"];
        assert_eq!(b.status, "ok", "{v}");
        assert_eq!(Some(json!(b.percent)), expect.get("percent").cloned(), "{v}");
        assert_eq!(json!(b.charging), expect["charging"], "{v}");
        assert_eq!(json!(b.low_warning), expect["low_warning"], "{v}");
        assert_eq!(b.connection, connection.as_str());
    }
    let other = s.battery_from_reply(MS, Connection::Omni, &[0x03, 0x12, 0x01]).unwrap();
    assert_eq!(other.status, "error", "a reply to another query");
}

/// The GATT captures read as their `expect`; 0 is asleep, above 100 or nothing an error.
#[test]
fn gatt_battery_levels() {
    let registry = Registry::bundled().unwrap();
    let p = protocol_json();
    for c in p["bluetooth"]["captures"].as_array().unwrap() {
        if c["characteristic"] != "2A19" {
            continue;
        }
        let device = if c["device"] == "keyboard" { KB } else { MS };
        let level = hex::parse(c["value"].as_str().unwrap()).unwrap();
        let b = squire_core::bluez::gatt_battery(&registry, device, &level).unwrap();
        assert_eq!(json!(b.percent), c["expect"]["percent"]);
        assert_eq!((b.connection.as_str(), b.status.as_str()), ("bluetooth", "ok"));
    }
    let status = |level: &[u8]| squire_core::bluez::gatt_battery(&registry, MS, level).unwrap().status;
    assert_eq!(status(&[0]), "asleep");
    assert_eq!(status(&[101]), "error");
    assert_eq!(status(&[]), "error");
    assert!(squire_core::bluez::gatt_battery(&registry, "no-such-model", &[50]).is_none());
}

// --- untested models ----------------------------------------------------------------------------------------------

/// devices.json with the mouse's commands untested; `names` = only these (all when empty).
fn untested_mouse(names: &[&str]) -> Sessions {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../devices.json");
    let mut data: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mouse = data["devices"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|d| d["id"] == MS)
        .unwrap();
    for c in mouse["commands"].as_array_mut().unwrap() {
        if names.is_empty() || names.contains(&c["name"].as_str().unwrap()) {
            c["status"] = json!("untested");
            c["source"] = json!("g-helper");
            c.as_object_mut().unwrap().remove("approved");
        }
    }
    Sessions::new(Registry::from_value(data).unwrap())
        .unwrap()
        .with_clock(Box::new(NoWait::default()))
}

/// Reads of an untested model are sent without asking.
#[test]
fn untested_reads_are_sent() {
    let s = untested_mouse(&[]);
    let fake = Fake::omni(Keris::default());
    let settings = s.read_settings(&fake, MS).unwrap();
    assert_eq!(settings.status(), "ok");
    assert!(fake.sent.borrow().iter().all(|p| p[1] == 0x12), "reads only");
    assert!(fake.sent.borrow().len() > 5, "every read, battery included");
}

/// An untested write is refused until the user accepts untested writes for the model; nothing is written. A dry
/// run needs no acceptance; after it, the write and the save go out.
#[test]
fn untested_writes_wait_for_acceptance() {
    let s = untested_mouse(&[]);
    let fake = Fake::omni(Keris::default());
    let error = s.write_verified(&fake, &led_change(&s), MS, true, false).unwrap_err();
    assert!(error.0.contains("untested on the ROG Keris II Origin"), "{}", error.0);
    assert!(fake.sent.borrow().iter().all(|p| p[1] == 0x12), "no write, no save");
    let polling = mouse_caps(&s).polling().unwrap().change(1000).unwrap();
    assert_eq!(
        s.write_verified(&NoTransport, &polling, MS, false, true)
            .unwrap()
            .status,
        "dry-run"
    );

    assert!(s.needs_acceptance(MS, "led_zones", false));
    assert!(
        !s.needs_acceptance(KB, "kb_lighting", true),
        "the keyboard stays tested"
    );
    s.accept_untested(MS);
    assert!(s.is_accepted(MS) && !s.is_accepted(KB));
    assert!(!s.needs_acceptance(MS, "led_zones", true));
    let result = s.write_verified(&fake, &led_change(&s), MS, true, false).unwrap();
    assert_eq!((result.status.as_str(), result.saved), ("ok", true));
}

/// The device report's log hears of each write sent to an untested model, with its feature; not of a refused
/// write, a dry run, or a write to a tested model.
#[test]
fn writes_to_an_untested_model_are_noted() {
    let heard: Arc<Mutex<Vec<(String, String, String)>>> = Arc::default();
    let note = {
        let heard = Arc::clone(&heard);
        Arc::new(move |device: &str, r: &WriteResult| {
            let feature = r.feature.clone().unwrap_or_default();
            heard.lock().unwrap().push((device.into(), feature, r.status.clone()));
        })
    };
    let s = untested_mouse(&[]).with_write_note(note.clone());
    let fake = Fake::omni(Keris::default());
    assert!(s.write_verified(&fake, &led_change(&s), MS, false, false).is_err());
    let polling = mouse_caps(&s).polling().unwrap().change(1000).unwrap();
    s.write_verified(&NoTransport, &polling, MS, false, true).unwrap();
    s.accept_untested(MS);
    s.write_verified(&fake, &led_change(&s), MS, false, false).unwrap();
    assert_eq!(
        *heard.lock().unwrap(),
        [(MS.to_owned(), "led_zones".to_owned(), "ok".to_owned())]
    );

    let tested = sessions().with_write_note(note);
    tested
        .write_verified(&fake, &led_change(&tested), MS, false, false)
        .unwrap();
    assert_eq!(heard.lock().unwrap().len(), 1, "the tested model is not logged");
}

/// Which capabilities are untested: their own writes, or every writing one when the save is untested. A save that
/// is untested asks only when the edit saves.
#[test]
fn untested_capabilities_and_the_save() {
    let all = ["led_zones", "dpi", "polling", "sensor", "surface", "power"];
    assert_eq!(untested_mouse(&[]).untested_capabilities(MS), all);
    assert_eq!(untested_mouse(&["led"]).untested_capabilities(MS), ["led_zones"]);
    assert!(
        untested_mouse(&["led_logo"]).untested_capabilities(MS).is_empty(),
        "a read alone"
    );
    assert!(sessions().untested_capabilities(MS).is_empty());
    let s = untested_mouse(&["save"]);
    assert_eq!(s.untested_capabilities(MS), all);
    assert!(s.needs_acceptance(MS, "polling", true));
    assert!(!s.needs_acceptance(MS, "polling", false));
    assert!(!untested_mouse(&["led"]).needs_acceptance(MS, "polling", true));
}

/// The windows' model list names where an untested model's commands come from; the report the Mac window shows is
/// built from its settings JSON and the write log.
#[test]
fn the_model_list_and_the_report_of_an_untested_model() {
    let s = untested_mouse(&[]);
    let models: Value = serde_json::from_str(&squire_core::api::devices_with(&s).unwrap()).unwrap();
    let source = |id: &str| models.as_array().unwrap().iter().find(|m| m["id"] == id).unwrap()["source"].clone();
    assert_eq!((source(MS), source(KB)), (json!("g-helper"), Value::Null));

    let settings = squire_core::api::settings_json(&s.read_settings(&Fake::omni(Keris::default()), MS).unwrap())
        .unwrap()
        .to_string();
    let (text, url) = squire_core::api::report_with(&s, MS, Some(&settings), "0.12.0", "macos", None).unwrap();
    assert!(
        text.contains("ROG Keris II Origin") && text.contains("0.12.0"),
        "{text}"
    );
    assert!(
        url.starts_with("https://github.com/") && url.contains("os=macOS"),
        "{url}"
    );
    assert!(
        squire_core::api::report_with(&s, MS, None, "0.12.0", "macos", None).is_ok(),
        "before a read"
    );
    assert!(squire_core::api::report_with(&s, "no-such-model", None, "0.12.0", "macos", None).is_err());
}

// --- receiver pair list -------------------------------------------------------------------------------------------

/// A model the receiver does not list is not asked on it: no battery, settings or write for the mouse when only the
/// keyboard is paired. The list is read once per call.
#[test]
fn a_model_not_paired_to_the_receiver_is_not_asked() {
    let fake = Fake::new(omni_collections(), both()).paired(&[(0x1b06, 0x02)]);
    let s = sessions();
    let results = s.read_batteries(&fake).unwrap();
    let got: Vec<_> = results.iter().map(|b| (b.device.as_str(), b.percent)).collect();
    assert_eq!(got, [(KB, Some(90))]);
    assert_eq!(fake.pair_reads.borrow().len(), 1, "once per call, not per model");
    assert_eq!(s.read_settings(&fake, MS).unwrap().status(), "not-found");
    let snapping = s
        .allowlist()
        .capabilities(MS)
        .unwrap()
        .sensor()
        .unwrap()
        .snapping_change(true)
        .unwrap();
    assert_eq!(
        s.write_verified(&fake, &snapping, MS, false, false).unwrap().status,
        "not-found"
    );
    assert!(fake.sent.borrow().iter().all(|p| p[0] == 0x02), "nothing for the mouse");
}

/// The owner's capture lists both devices: both are read, as before pair lists.
#[test]
fn both_paired_are_both_read() {
    let fake = Fake::new(omni_collections(), both());
    let results = sessions().read_all(&fake, None).unwrap();
    let got: Vec<_> = results.iter().map(|b| (b.device.as_str(), b.percent)).collect();
    assert_eq!(got, [(KB, Some(90)), (MS, Some(12))]);
    assert_eq!(*fake.pair_reads.borrow(), ["omni-if2"]);
}

/// Models from G-Helper behind the Omni: the pair list names them (Keris II Ace by its second slot pid, Azoth), so
/// they are read there and the tested models, not paired, are not.
#[test]
fn models_from_g_helper_are_read_where_the_pair_list_holds_them() {
    let fake = Fake::new(omni_collections(), both()).paired(&[(0x1a85, 0x02), (0x1b18, 0x03)]);
    let results = sessions().read_batteries(&fake).unwrap();
    let got: Vec<_> = results
        .iter()
        .map(|b| (b.device.as_str(), b.percent, b.low_warning))
        .collect();
    assert_eq!(got, [("keris-ii-ace", Some(12), None), ("azoth", Some(90), None)]);
}

/// A receiver that does not answer its pair list: the models behind one report ID would all read the same reply,
/// so only the first of each (the tested one) is tried, as before pair lists.
#[test]
fn an_unreadable_pair_list_tries_the_first_model_per_report_id() {
    let mut fake = Fake::new(omni_collections(), both());
    fake.pair_list = None;
    let results = sessions().read_all(&fake, None).unwrap();
    let got: Vec<_> = results.iter().map(|b| (b.device.as_str(), b.percent)).collect();
    assert_eq!(got, [(KB, Some(90)), (MS, Some(12))]);
}

/// Windows: the list goes to the receiver's own collection (COL01), a sibling of the device's path; a second
/// receiver gets its own read (the models the first one does not hold look there).
#[test]
fn windows_reads_the_pair_list_on_the_receivers_collection() {
    let path = |instance: &str, col: u8| {
        format!(
            r"\\?\HID#VID_0B05&PID_1ACE&MI_02&COL{col:02}#8&{instance}&0&000{}#{{4d1e55b2-f16f-11cf-88cb-001111000030}}",
            col - 1
        )
    };
    let mut infos = Vec::new();
    for instance in ["aaaa1111", "bbbb2222"] {
        for (col, page) in [(3, 0xff02), (2, 0xff01), (1, 0xff00)] {
            infos.push(info(&path(instance, col), OMNI, page, 2));
        }
    }
    let mut fake = Fake::new(infos, both());
    fake.collections = true;
    let results = sessions().read_batteries(&fake).unwrap();
    let got: Vec<_> = results.iter().map(|b| (b.device.as_str(), b.percent)).collect();
    assert_eq!(got, [(KB, Some(90)), (MS, Some(12))]);
    assert_eq!(*fake.pair_reads.borrow(), [path("aaaa1111", 1), path("bbbb2222", 1)]);
}

/// protocol.json's capture parses to its `expect`.
#[test]
fn pair_list_capture_parses() {
    let p = protocol_json();
    let v = &p["receiver"]["pair_list"][0];
    let reply = hex::parse(v["reply"].as_str().unwrap()).unwrap();
    let paired = squire_core::receiver::parse_pair_list(&reply[1..]);
    let expect: Vec<(String, String)> = v["expect"]["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["pid"].as_str().unwrap().to_owned(),
                s["report_id"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let got: Vec<(String, String)> = paired
        .iter()
        .map(|p| (format!("{:04x}", p.pid), format!("{:02x}", p.report_id)))
        .collect();
    assert_eq!(got, expect);
    assert_eq!(v["expect"]["count"], reply[3]);
}
