//! Sessions: talking to one device at a time.
//!
//! A session opens the device's vendor collection on one route after the other (receiver first, then the cable),
//! checks that the device is awake with its battery read, and then sends only what the allowlist gate lets
//! through: the device's confirmed reads, writes its capabilities accept (and only as writes), with the report ID
//! of that device's route.
//!
//! - `read_batteries`: level and charging of every device; the first route with a value wins.
//! - `read_settings`: every confirmed read of one device, each reply parsed by its capabilities.
//! - `write_verified`: the one write path: awake check, read the value, write (each chunk echoed or acknowledged
//!   before the next), read back, and save only when asked, only if the read-back matched, and counted only when
//!   the save is echoed.
//!
//! A write devices.json marks untested (a model nobody checked with Squire) is sent only after the user accepted
//! untested writes for that model (`accept_untested`: the window's dialog, the CLI's `--untested`); reads of such a
//! model are sent like confirmed ones.
//!
//! "Asleep" holds for one path only: the unused one of two receivers answers `ff aa`, and the search goes on.
//!
//! On a receiver with a pair list, a path is used for a model only if the list read there holds the model's
//! `paired_pids`: several models share a report ID on the Omni. The list is read once per receiver and call; a list
//! that cannot be read leaves the path to be tried as before.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::Value;

use crate::allowlist::Allowlist;
use crate::battery::Battery;
use crate::capabilities::{Change, DeviceCapabilities, Refused};
use crate::hex;
use crate::protocol::{self, Exchange, Status};
use crate::receiver::{parse_pair_list, receiver_instance, Paired, PAIR_LIST_ECHO};
use crate::registry::{Connection, Device, Registry};
use crate::routes::{build_targets, Target};
use crate::settings::Settings;
use crate::text;
use crate::transport::{enumerate_paths, Clock, HidDevice, OpenError, SystemClock, Transport};

/// A multi-chunk write (keyboard gradient, quicksand) whose chunk is answered only with `ff aa` is repeated once
/// in full after this pause: via the Omni the Falchion refuses the last chunk whenever the first lands in the radio
/// link's slow slot, and a repeat lands in the fast one (protocol.json keyboard_writes.omni_chunk_timing).
pub const CHUNK_REPEAT_PAUSE: Duration = Duration::from_millis(300);
/// The pause before the next path when one gave no value.
pub const NEXT_PATH_PAUSE: Duration = Duration::from_millis(50);

/// What a write did.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct WriteResult {
    /// ok | mismatch | asleep | no-response | no-access | not-found | error | dry-run.
    pub status: String,
    /// Every packet sent (or that a dry run would send), as hex.
    pub sent: Vec<String>,
    /// The value read before the write (`None`: not read).
    pub before: Option<Value>,
    /// The value read back after it (`None`: not read).
    pub after: Option<Value>,
    /// The save was sent and echoed.
    pub saved: bool,
    /// What went wrong, or a remark.
    pub message: String,
    /// The settings as read back (only the fields of the edit's reads are filled; `None`: not read back). For a UI
    /// that shows the device as it is now; not part of `--json`.
    #[serde(skip)]
    pub after_settings: Option<Settings>,
    /// The capability whose write was sent (`None`: nothing written); for the device report's log.
    #[serde(skip)]
    pub feature: Option<String>,
}

impl WriteResult {
    fn new(status: &str, sent: Vec<String>) -> Self {
        WriteResult {
            status: status.into(),
            sent,
            before: None,
            after: None,
            saved: false,
            message: String::new(),
            after_settings: None,
            feature: None,
        }
    }
}

/// A device path as Python's `--debug` shows it (hidapi and hidraw paths are bytes there): `b'/dev/hidraw9'`.
pub fn path_repr(path: &str) -> String {
    format!("b{}", text::quote(path))
}

/// How --dry-run names a route.
fn route_label(connection: Connection) -> &'static str {
    match connection {
        Connection::Omni => "Omni",
        other => other.as_str(),
    }
}

/// The pair lists read during one call, per physical receiver (`receiver_instance`); `None` = not readable there.
type PairLists = RefCell<HashMap<String, Option<Vec<Paired>>>>;

/// One try on an open device.
enum Attempt {
    /// A chunk of a multi-chunk echoed write was refused: try once more in full.
    Repeat,
    /// Whether the device was awake, and the result.
    Done(bool, Box<WriteResult>),
}

/// The device sessions of every model in a registry.
pub struct Sessions {
    registry: Registry,
    targets: Vec<Target>,
    allowlist: Allowlist,
    clock: Box<dyn Clock>,
    log: Arc<dyn Fn(&str) + Send + Sync>,
    /// The models whose untested writes the user accepted.
    accepted: RwLock<HashSet<String>>,
    /// Told each write sent to an untested model (the device report's log, squire-io).
    noted: Option<WriteNote>,
}

/// Told the model id and the result of a write that was sent.
pub type WriteNote = Arc<dyn Fn(&str, &WriteResult) + Send + Sync>;

impl Sessions {
    /// Sessions for every model of `registry`, with the real clock and no debug output.
    pub fn new(registry: Registry) -> Result<Self, Refused> {
        let targets = build_targets(&registry);
        let allowlist = Allowlist::new(&registry, &targets)?;
        Ok(Sessions {
            registry,
            targets,
            allowlist,
            clock: Box::new(SystemClock),
            log: Arc::new(|_| {}),
            accepted: RwLock::new(HashSet::new()),
            noted: None,
        })
    }

    /// The same sessions with another clock (tests: one that does not wait).
    pub fn with_clock(mut self, clock: Box<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// The same sessions with debug output (`--debug`): every packet and reply, prefixed with the model id.
    pub fn with_log(mut self, log: Arc<dyn Fn(&str) + Send + Sync>) -> Self {
        self.log = log;
        self
    }

    /// The same sessions telling `note` each write sent to a model with untested commands (not dry runs, not a
    /// device that was asleep or not found): the device report's log.
    pub fn with_write_note(mut self, note: WriteNote) -> Self {
        self.noted = Some(note);
        self
    }

    /// The user accepted untested writes for model `device` (the window's dialog, `--untested`); until then they
    /// are refused when they would be sent.
    pub fn accept_untested(&self, device: &str) {
        self.accepted
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(device.to_owned());
    }

    /// Whether the user accepted untested writes for model `device`.
    pub fn is_accepted(&self, device: &str) -> bool {
        self.accepted
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(device)
    }

    /// The capabilities of model `device` with an untested write, in devices.json's order; an untested save makes
    /// every capability that writes untested (what the window marks).
    pub fn untested_capabilities(&self, device: &str) -> Vec<&str> {
        let Some(caps) = self.allowlist.capabilities(device) else {
            return Vec::new();
        };
        let save = self.save_untested(device);
        caps.iter()
            .filter(|cap| self.writes_untested(device, cap.name()) || (save && !cap.prefixes().is_empty()))
            .map(|cap| cap.name())
            .collect()
    }

    /// What a settings window marks untested on model `device`: the capabilities it writes with an untested write
    /// (`untested_capabilities` without those only the command line writes, `capabilities::CLI_ONLY`), and where
    /// the untested commands it sends come from (`None`: none; the commands only those capabilities send are left
    /// out, reads included).
    pub fn window_untested(&self, device: &str) -> (Vec<&str>, Option<&str>) {
        let cli_only = |name: &str| crate::capabilities::CLI_ONLY.contains(&name);
        let untested = self
            .untested_capabilities(device)
            .into_iter()
            .filter(|name| !cli_only(name))
            .collect();
        let Some(model) = self.registry.by_id(device) else {
            return (untested, None);
        };
        let caps = self.allowlist.capabilities(device);
        let (prefixes, reads) = caps.map_or_else(Default::default, |c| c.cli_only_commands());
        let source = model
            .commands()
            .iter()
            .filter(|c| c.is_untested())
            .filter(|c| !reads.contains(&c.name()) && !c.prefixes().iter().any(|p| prefixes.contains(p)))
            .map(|c| c.source().unwrap_or("another tool"))
            .next();
        (untested, source)
    }

    /// Whether a write of `capability` to model `device` (and saving, if `save`) would send an untested write the
    /// user has not accepted: the window asks first.
    pub fn needs_acceptance(&self, device: &str, capability: &str, save: bool) -> bool {
        !self.is_accepted(device) && (self.writes_untested(device, capability) || (save && self.save_untested(device)))
    }

    /// Whether one of the capability's own write prefixes is untested on the model.
    fn writes_untested(&self, device: &str, capability: &str) -> bool {
        let (Some(model), Some(cap)) = (
            self.registry.by_id(device),
            self.allowlist.capabilities(device).and_then(|c| c.get(capability)),
        ) else {
            return false;
        };
        cap.prefixes().iter().any(|p| model.is_untested(p))
    }

    /// Whether the model's save command is untested.
    fn save_untested(&self, device: &str) -> bool {
        let (Some(model), Some(caps)) = (self.registry.by_id(device), self.allowlist.capabilities(device)) else {
            return false;
        };
        caps.save_command().is_some_and(|c| model.is_untested(c))
    }

    /// The models.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The gate every packet goes through.
    pub fn allowlist(&self) -> &Allowlist {
        &self.allowlist
    }

    /// Every HID route, in the order they are tried.
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    /// One model's HID routes, in the order they are tried.
    pub fn targets_of(&self, device: &str) -> Vec<&Target> {
        self.targets.iter().filter(|t| t.device == device).collect()
    }

    /// A model's route over one connection.
    pub fn target(&self, device: &str, connection: Connection) -> Option<&Target> {
        self.targets
            .iter()
            .find(|t| t.device == device && t.connection == connection)
    }

    fn model(&self, device: &str) -> Result<&Device, Refused> {
        self.registry
            .by_id(device)
            .ok_or_else(|| Refused(format!("unknown device '{device}'")))
    }

    fn caps(&self, device: &str) -> Result<&DeviceCapabilities, Refused> {
        self.allowlist
            .capabilities(device)
            .ok_or_else(|| Refused(format!("unknown device '{device}'")))
    }

    /// The only way packets are built: the allowlist gate (see `Allowlist::packet`).
    pub fn packet(
        &self,
        report_id: Option<u8>,
        command: &[u8],
        length: usize,
        write: bool,
        device: &str,
    ) -> Result<Vec<u8>, Refused> {
        self.allowlist.packet(device, report_id, command, length, write)
    }

    /// Send one allowlisted command over `target` and wait for its echo (as many bytes as devices.json says), or
    /// for its acknowledgement where the device answers with other bytes (per-key colours).
    pub fn exchange(
        &self,
        dev: &mut dyn HidDevice,
        target: &Target,
        command: &[u8],
        write: bool,
    ) -> Result<Exchange, Refused> {
        let model = self.model(&target.device)?;
        if write && model.is_untested(command) && !self.is_accepted(&target.device) {
            return Err(Refused(format!(
                "{} is untested on the {}: accept untested writes for it first",
                hex::format(command),
                model.name()
            )));
        }
        let echo = match self.caps(&target.device)?.reply_expected(command) {
            Some(ack) => ack,
            None => command[..model.echo_length(command).min(command.len())].to_vec(),
        };
        let build = |length: usize| self.packet(target.report_id, command, length, write, &target.device);
        let log = |line: &str| (self.log)(&format!("[{}] {line}", target.device));
        protocol::exchange(dev, target.report_id, &target.report_lengths, &echo, &build, &log)
    }

    fn open<'t>(
        &self,
        transport: &'t dyn Transport,
        path: &str,
        target: &Target,
    ) -> Result<Box<dyn HidDevice + 't>, OpenError> {
        transport.open(path).inspect_err(|e| {
            (self.log)(&format!("[{}] open {} failed: {e}", target.device, path_repr(path)));
        })
    }

    fn paths(&self, transport: &dyn Transport, target: &Target) -> Vec<String> {
        enumerate_paths(transport, self.registry.vendor_id(), target.pid, target.interface)
    }

    // --- receivers ---------------------------------------------------------------------------------------------

    /// Whether `path` may be used for `target`: not when it is a receiver path whose pair list does not hold the
    /// model. Off a receiver, without a paired pid or without a confirmed pair list: yes, as before pair lists.
    /// When the list cannot be read: only for the first model of that report ID, as the models behind it would all
    /// read the same reply.
    fn paired_here(&self, transport: &dyn Transport, path: &str, target: &Target, lists: &PairLists) -> bool {
        let Some(receiver) = target.receiver.as_deref().filter(|_| !target.paired_pids.is_empty()) else {
            return true;
        };
        if self.allowlist.pair_list(receiver).is_none() {
            return true;
        }
        let key = receiver_instance(path);
        let cached = lists.borrow().get(&key).cloned();
        let list = match cached {
            Some(list) => list,
            None => {
                let list = self.read_pair_list(transport, receiver, &key, path);
                lists.borrow_mut().insert(key, list.clone());
                list
            }
        };
        let log = |line: String| (self.log)(&format!("[{}] {line}", target.device));
        match list {
            // the models behind one report ID cannot be told apart: the first in devices.json (a tested one) only
            None if self.first_on_report_id(target) => {
                log(format!("pair list of {} not read: trying it", path_repr(path)));
                true
            }
            None => false,
            Some(list) => match list.iter().find(|p| target.paired_pids.contains(&p.pid)) {
                Some(p) => {
                    let pid = p.pid;
                    if Some(p.report_id) != target.report_id {
                        log(format!(
                            "paired as {pid:04x} with report id {:02x}, devices.json says {}",
                            p.report_id,
                            text::opt(target.report_id)
                        ));
                    }
                    true
                }
                None => {
                    let pids: Vec<String> = target.paired_pids.iter().map(|p| format!("{p:04x}")).collect();
                    log(format!(
                        "{} is not paired to {}: skipped",
                        pids.join(" / "),
                        path_repr(path)
                    ));
                    false
                }
            },
        }
    }

    /// Whether `target` is the first receiver target of its receiver and report ID, in devices.json's order.
    fn first_on_report_id(&self, target: &Target) -> bool {
        self.targets
            .iter()
            .find(|t| t.receiver == target.receiver && t.report_id == target.report_id)
            .is_some_and(|t| t.device == target.device)
    }

    /// The devices paired to the receiver behind `path`, read on the first of its paths that answers (`path`
    /// first; on Windows the list's own collection is another path of the same receiver), or `None`.
    fn read_pair_list(&self, transport: &dyn Transport, receiver: &str, key: &str, path: &str) -> Option<Vec<Paired>> {
        let (command, report_id) = self.allowlist.pair_list(receiver)?;
        let model = self.registry.receiver(receiver)?;
        let mut paths: Vec<String> = enumerate_paths(
            transport,
            self.registry.vendor_id(),
            model.pid(),
            Some(model.interface()),
        )
        .into_iter()
        .filter(|p| receiver_instance(p) == key)
        .collect();
        paths.sort_by_key(|p| p != path); // stable: the path in use first
        let log = |line: &str| (self.log)(&format!("[{receiver}] {line}"));
        let build = |length: usize| {
            self.allowlist
                .receiver_packet(receiver, Some(report_id), command, length)
        };
        let echo = &command[..PAIR_LIST_ECHO.min(command.len())];
        for p in paths {
            let Ok(mut dev) = transport.open(&p) else {
                continue;
            };
            log(&format!("pair list on {}", path_repr(&p)));
            match protocol::exchange(
                dev.as_mut(),
                Some(report_id),
                model.report_lengths(),
                echo,
                &build,
                &log,
            ) {
                Ok(ex) if ex.status == Status::Ok => {
                    let list = parse_pair_list(ex.payload());
                    let shown: Vec<String> = list
                        .iter()
                        .map(|p| format!("{:04x} (report id {:02x})", p.pid, p.report_id))
                        .collect();
                    log(&format!("paired: {}", shown.join(", ")));
                    return Some(list);
                }
                Ok(_) => continue,
                Err(refused) => {
                    log(&format!("pair list refused: {}", refused.0));
                    return None;
                }
            }
        }
        None
    }

    // --- battery -----------------------------------------------------------------------------------------------

    fn empty_battery(target: &Target, status: &str) -> Battery {
        Battery {
            device: target.device.clone(),
            name: target.name.clone(),
            connection: target.connection.as_str().into(),
            percent: None,
            charging: false,
            status: status.into(),
            low_warning: None,
            raw: String::new(),
            kind: target.kind.as_str().into(),
        }
    }

    /// The battery of the device behind `target` on an open device. 0 % and not charging = asleep.
    pub fn query(&self, dev: &mut dyn HidDevice, target: &Target) -> Result<Battery, Refused> {
        let mut result = Self::empty_battery(target, "ok");
        let ex = self.exchange(dev, target, &target.query, false)?;
        result.raw = ex.raw.clone();
        if ex.status != Status::Ok {
            result.status = ex.status.as_str().into();
            return Ok(result);
        }
        self.fill_battery(&mut result, target, &ex.reply, ex.base)?;
        Ok(result)
    }

    /// The battery a captured reply of `device` over `connection` shows, without a device (`--demo`). The reply
    /// starts with the report ID on a numbered route; one that does not echo the battery query is an error reading.
    pub fn battery_from_reply(&self, device: &str, connection: Connection, reply: &[u8]) -> Result<Battery, Refused> {
        let target = self
            .target(device, connection)
            .ok_or_else(|| Refused(format!("{device} has no {} route", connection.as_str())))?;
        let mut result = Self::empty_battery(target, "ok");
        result.raw = crate::hex::format(reply);
        match protocol::find_echo(reply, &target.query) {
            Some(base) => self.fill_battery(&mut result, target, reply, base)?,
            None => result.status = "error".into(),
        }
        Ok(result)
    }

    /// Level, charging and warning level from a reply whose echo starts at `base`; 0 % and not charging = asleep.
    fn fill_battery(&self, result: &mut Battery, target: &Target, reply: &[u8], base: usize) -> Result<(), Refused> {
        let battery = self
            .caps(&target.device)?
            .battery()
            .ok_or_else(|| Refused(format!("{}: no battery capability", target.device)))?;
        let (percent, charging) = battery.reading(reply, base);
        match percent {
            Some(p) if p > 0 || charging => {
                result.percent = Some(p);
                result.charging = charging;
                result.low_warning = battery.warning(reply, base);
            }
            _ => result.status = "asleep".into(),
        }
        Ok(())
    }

    /// The battery of every device over HID, in devices.json's order; the first route with a value wins.
    pub fn read_batteries(&self, transport: &dyn Transport) -> Result<Vec<Battery>, Refused> {
        let _lock = transport.lock();
        let lists = PairLists::default();
        let mut found: Vec<Battery> = Vec::new();
        for target in &self.targets {
            if found.iter().any(|b| b.device == target.device && b.percent.is_some()) {
                continue; // already have a value (e.g. via the receiver): skip the other route
            }
            for path in self.paths(transport, target) {
                if !self.paired_here(transport, &path, target, &lists) {
                    continue;
                }
                (self.log)(&format!(
                    "[{}] open {} (report id {})",
                    target.device,
                    path_repr(&path),
                    text::opt(target.report_id)
                ));
                let mut dev = match self.open(transport, &path, target) {
                    Ok(dev) => dev,
                    Err(OpenError::PermissionDenied(e)) => {
                        if !found.iter().any(|b| b.device == target.device) {
                            // Linux without the udev rule: say so instead of "not found"
                            let mut b = Self::empty_battery(target, "no-access");
                            b.raw = e;
                            found.push(b);
                        }
                        continue;
                    }
                    Err(OpenError::Other(_)) => continue,
                };
                let result = self.query(dev.as_mut(), target)?;
                drop(dev);
                let has_value = result.percent.is_some();
                match found.iter_mut().find(|b| b.device == target.device) {
                    None => found.push(result),
                    Some(previous)
                        if previous.percent.is_none()
                            && (has_value || error_hides(&previous.status, &result.status)) =>
                    {
                        *previous = result;
                    }
                    Some(_) => {}
                }
                if has_value {
                    break;
                }
                self.clock.sleep(NEXT_PATH_PAUSE);
            }
        }
        let order: Vec<&str> = self.registry.devices().iter().map(|d| d.id()).collect();
        found.sort_by_key(|b| order.iter().position(|id| *id == b.device));
        Ok(found)
    }

    /// HID first (receiver, cable); `bluetooth` is asked only when a device has no HID value, and fills it in.
    pub fn read_all(
        &self,
        transport: &dyn Transport,
        bluetooth: Option<&dyn Fn() -> Vec<Battery>>,
    ) -> Result<Vec<Battery>, Refused> {
        let results = self.read_batteries(transport)?;
        // Bluetooth only for a model that has a Bluetooth route and no HID value
        let complete = self
            .registry
            .devices()
            .iter()
            .filter(|d| d.route(Connection::Bluetooth).is_some())
            .all(|d| results.iter().any(|b| b.device == d.id() && b.percent.is_some()));
        match bluetooth {
            Some(read) if !complete => Ok(best_reading(&results, &read(), &self.order())),
            _ => Ok(results),
        }
    }

    fn order(&self) -> Vec<String> {
        self.registry.devices().iter().map(|d| d.id().to_owned()).collect()
    }

    // --- settings ----------------------------------------------------------------------------------------------

    /// The current settings of one device (active profile only; never switches profiles): the battery read as the
    /// awake check, then every other confirmed read, each parsed by the capabilities. A read that fails is kept in
    /// `raw` with its status; the rest still count.
    pub fn read_settings(&self, transport: &dyn Transport, device: &str) -> Result<Settings, Refused> {
        let model = self.model(device)?;
        let caps = self.caps(device)?;
        let battery_read = caps
            .battery()
            .ok_or_else(|| Refused(format!("{device}: no battery capability")))?
            .read_name()
            .to_owned();
        let _lock = transport.lock();
        let mut result = Settings::new(model.kind(), model.name(), "");
        result.set_status("not-found");
        let lists = PairLists::default();
        for target in self.targets_of(device) {
            for path in self.paths(transport, target) {
                if !self.paired_here(transport, &path, target, &lists) {
                    continue;
                }
                let mut dev = match self.open(transport, &path, target) {
                    Ok(dev) => dev,
                    Err(OpenError::PermissionDenied(_)) => {
                        result.set_status("no-access");
                        continue;
                    }
                    Err(OpenError::Other(_)) => continue,
                };
                let mut settings = Settings::new(model.kind(), &target.name, target.connection.as_str());
                let battery = self.exchange(dev.as_mut(), target, &target.query, false)?;
                if battery.status != Status::Ok {
                    settings.set_status(battery.status.as_str());
                    if !error_hides(settings.status(), result.status()) {
                        result = settings;
                    }
                    continue; // asleep here; maybe it is on the other route
                }
                settings
                    .raw_mut()
                    .insert("battery".into(), hex::format(battery.payload()));
                caps.parse(&mut settings, "battery", battery.payload());
                for (read, command) in model.reads(true) {
                    if read == battery_read {
                        continue;
                    }
                    let ex = self.exchange(dev.as_mut(), target, command, false)?;
                    if ex.status != Status::Ok {
                        settings.raw_mut().insert(read.into(), ex.status.as_str().into());
                        continue;
                    }
                    settings.raw_mut().insert(read.into(), hex::format(ex.payload()));
                    caps.parse(&mut settings, read, ex.payload());
                }
                return Ok(settings);
            }
        }
        Ok(result)
    }

    // --- writes ------------------------------------------------------------------------------------------------

    /// The one write path: check the device is awake, read the value, write, read it back, and save only when asked
    /// and only if the read-back matched. Packets built on the value read before are checked once built; a list of
    /// packets (gradient chunks) is sent in order, each echoed before the next, then read back once. Refused (an
    /// error, nothing sent from then on) for a packet the device's allowlist does not take.
    pub fn write_verified(
        &self,
        transport: &dyn Transport,
        change: &Change,
        device: &str,
        save: bool,
        dry_run: bool,
    ) -> Result<WriteResult, Refused> {
        let result = self.write_checked(transport, change, device, save, dry_run)?;
        let untested = self.registry.by_id(device).is_some_and(Device::has_untested);
        if let (Some(note), true, true) = (&self.noted, untested, result.feature.is_some()) {
            note(device, &result);
        }
        Ok(result)
    }

    fn write_checked(
        &self,
        transport: &dyn Transport,
        change: &Change,
        device: &str,
        save: bool,
        dry_run: bool,
    ) -> Result<WriteResult, Refused> {
        let caps = self.caps(device)?;
        let save_command = caps.save_command().map(<[u8]>::to_vec);
        if save && save_command.is_none() {
            return Err(Refused(format!("{device} has no save command")));
        }
        let save_command = save_command.unwrap_or_default();
        if let Some(commands) = change.fixed_commands() {
            for c in commands {
                if !caps.is_allowed_write(c) {
                    return Err(Refused(format!(
                        "not on the {device} write allowlist: {}",
                        hex::format(c)
                    )));
                }
            }
            if dry_run {
                // no device needed: the bytes for every route, then the save for every route
                let mut sent = Vec::new();
                let saves = if save { vec![save_command.clone()] } else { Vec::new() };
                for shown in [commands.to_vec(), saves] {
                    for target in self.targets_of(device) {
                        let length = target.report_lengths[0];
                        for c in &shown {
                            let packet = self.packet(target.report_id, c, length, true, device)?;
                            sent.push(format!(
                                "{} … ({}, {length} bytes)",
                                hex::format(&packet[..c.len() + 1]),
                                route_label(target.connection)
                            ));
                        }
                    }
                }
                let mut result = WriteResult::new("dry-run", sent);
                result.message = "nothing sent".into();
                return Ok(result);
            }
        }

        let _lock = transport.lock();
        let mut result = WriteResult::new("not-found", Vec::new());
        let lists = PairLists::default();
        for target in self.targets_of(device) {
            for path in self.paths(transport, target) {
                if !self.paired_here(transport, &path, target, &lists) {
                    continue;
                }
                let mut dev = match self.open(transport, &path, target) {
                    Ok(dev) => dev,
                    Err(OpenError::PermissionDenied(_)) => {
                        result.status = "no-access".into();
                        continue;
                    }
                    Err(OpenError::Other(_)) => continue,
                };
                let mut sent = Vec::new();
                let mut outcome = self.attempt_write(
                    dev.as_mut(),
                    target,
                    change,
                    &save_command,
                    save,
                    dry_run,
                    &mut sent,
                    false,
                )?;
                if matches!(outcome, Attempt::Repeat) {
                    self.clock.sleep(CHUNK_REPEAT_PAUSE);
                    outcome = self.attempt_write(
                        dev.as_mut(),
                        target,
                        change,
                        &save_command,
                        save,
                        dry_run,
                        &mut sent,
                        true,
                    )?;
                }
                let Attempt::Done(awake, done) = outcome else {
                    unreachable!("the last try never asks for a repeat");
                };
                if awake {
                    return Ok(*done);
                }
                if !error_hides(&done.status, &result.status) {
                    result = *done;
                }
                // asleep on this path; maybe it is on another one
            }
        }
        Ok(result)
    }

    /// The edited value as the device shows it now, or `None` if a read failed.
    fn read_value(&self, dev: &mut dyn HidDevice, target: &Target, change: &Change) -> Result<Option<Value>, Refused> {
        Ok(self
            .read_change(dev, target, change)?
            .map(|settings| change.extract(&settings)))
    }

    /// The settings the edit's reads show now (each reply kept in `raw` under its read name), or `None` if a read
    /// failed.
    fn read_change(
        &self,
        dev: &mut dyn HidDevice,
        target: &Target,
        change: &Change,
    ) -> Result<Option<Settings>, Refused> {
        let model = self.model(&target.device)?;
        let caps = self.caps(&target.device)?;
        let mut settings = Settings::new(model.kind(), "", target.connection.as_str());
        for name in change.reads() {
            let command = model
                .read(name)
                .ok_or_else(|| Refused(format!("{}: no read {name:?}", target.device)))?;
            let ex = self.exchange(dev, target, command, false)?;
            if ex.status != Status::Ok {
                return Ok(None);
            }
            settings.raw_mut().insert(name.clone(), hex::format(ex.payload()));
            caps.parse(&mut settings, name, ex.payload());
        }
        Ok(Some(settings))
    }

    /// One try: awake check, read, write, read back, save.
    #[allow(clippy::too_many_arguments)]
    fn attempt_write(
        &self,
        dev: &mut dyn HidDevice,
        target: &Target,
        change: &Change,
        save_command: &[u8],
        save: bool,
        dry_run: bool,
        sent: &mut Vec<String>,
        last: bool,
    ) -> Result<Attempt, Refused> {
        let device = target.device.as_str();
        let caps = self.caps(device)?;
        let shown = |c: &[u8], n: usize| -> Result<String, Refused> {
            let packet = self.packet(target.report_id, c, target.report_lengths[0], true, device)?;
            Ok(hex::format(&packet[..n.min(packet.len())]))
        };
        let awake = self.exchange(dev, target, &target.query, false)?;
        if awake.status != Status::Ok {
            let mut result = WriteResult::new(awake.status.as_str(), sent.clone());
            result.message = format!("{device} not awake: nothing written");
            return Ok(Attempt::Done(false, Box::new(result)));
        }
        let mut result = WriteResult::new("error", Vec::new());
        result.before = self.read_value(dev, target, change)?;
        let commands = match change.fixed_commands() {
            Some(commands) => commands.to_vec(),
            None => {
                let Some(before) = &result.before else {
                    result.message = "could not read the current value: nothing written".into();
                    result.sent = sent.clone();
                    return Ok(Attempt::Done(true, Box::new(result)));
                };
                let commands = change.commands(before)?;
                for c in &commands {
                    if !caps.is_allowed_write(c) {
                        return Err(Refused(format!(
                            "not on the {device} write allowlist: {}",
                            hex::format(c)
                        )));
                    }
                }
                commands
            }
        };
        if dry_run {
            result.status = "dry-run".into();
            result.message = "nothing sent".into();
            for c in &commands {
                sent.push(format!(
                    "{} … ({} bytes)",
                    shown(c, c.len() + 1)?,
                    target.report_lengths[0]
                ));
            }
            if save {
                sent.push(format!("{} …", shown(save_command, 3)?));
            }
            result.sent = sent.clone();
            return Ok(Attempt::Done(true, Box::new(result)));
        }
        let chunked = commands.len() > 1;
        result.feature = commands
            .first()
            .and_then(|c| caps.owner_of(c))
            .map(|cap| cap.name().to_owned());
        for c in &commands {
            // matched on devices.json's echo: a lighting chunk on command + effect + chunk index, so a late echo of
            // the previous one is not taken for it
            let ex = self.exchange(dev, target, c, true)?;
            sent.push(shown(c, c.len() + 1)?);
            let acknowledged = caps.reply_expected(c).is_some();
            if ex.status == Status::Error || ((chunked || acknowledged) && ex.status != Status::Ok) {
                let refused = ex.status == Status::Asleep; // only ff aa came back, no echo
                let repeats = refused && chunked && !acknowledged;
                if repeats && !last {
                    return Ok(Attempt::Repeat);
                }
                let what = if refused { "refused (ff aa)" } else { ex.status.as_str() };
                let again = if repeats { ", also after one repeat" } else { "" };
                result.message = if ex.status == Status::Error {
                    ex.raw
                } else {
                    format!(
                        "chunk {}: {what}{again}; nothing saved",
                        hex::format(&c[..c.len().min(4)])
                    )
                };
                result.sent = sent.clone();
                return Ok(Attempt::Done(true, Box::new(result)));
            }
        }
        result.after_settings = self.read_change(dev, target, change)?;
        result.after = result.after_settings.as_ref().map(|s| change.extract(s));
        let after = result.after.clone().unwrap_or(Value::Null);
        let before = result.before.clone().unwrap_or(Value::Null);
        result.status = if change.matches(&after, &before) {
            "ok"
        } else {
            "mismatch"
        }
        .into();
        if result.status == "ok" && save {
            let saved = self.exchange(dev, target, save_command, true)?;
            sent.push(shown(save_command, 3)?);
            // saved only when the device echoes the save; ff aa or silence = not confirmed
            result.saved = saved.status == Status::Ok;
            if !result.saved {
                let reason = match saved.status {
                    Status::Asleep => "it answered ff aa".to_owned(),
                    Status::NoResponse => "no reply".to_owned(),
                    _ if !saved.raw.is_empty() => saved.raw,
                    other => other.as_str().to_owned(),
                };
                result.message = format!(
                    "written, but the save ({}) was not confirmed: {reason}",
                    hex::format(save_command)
                );
            }
        }
        result.sent = sent.clone();
        Ok(Attempt::Done(true, Box::new(result)))
    }
}

/// Whether keeping `status` would hide what another path said (`other`): a path that refuses the write says nothing
/// about the device, one that took it does. On Windows every collection is a path and takes its own report ID only, so
/// a sleeping device answers on one path and the others fail.
fn error_hides(status: &str, other: &str) -> bool {
    status == Status::Error.as_str() && [Status::Asleep.as_str(), Status::NoResponse.as_str()].contains(&other)
}

/// The best reading per device, in `order`: HID when it has a value, else Bluetooth's value, else HID's status,
/// else Bluetooth's (the rule of SquireCore's Bluetooth.merge).
pub fn best_reading(hid: &[Battery], bluetooth: &[Battery], order: &[String]) -> Vec<Battery> {
    let mut merged = Vec::new();
    for device in order {
        let wired = hid.iter().find(|b| &b.device == device);
        let ble = bluetooth.iter().find(|b| &b.device == device && b.percent.is_some());
        let choice = match wired {
            Some(w) if w.percent.is_some() => Some(w),
            _ => ble.or(wired).or_else(|| bluetooth.iter().find(|b| &b.device == device)),
        };
        merged.extend(choice.cloned());
    }
    merged
}
