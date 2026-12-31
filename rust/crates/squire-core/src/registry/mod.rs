//! Device models from devices.json: which devices Squire knows, how each is reached (routes), which commands may be
//! sent to it (with a confirmation status) and the parameters of its capabilities.
//!
//! Loading has two steps. `check` walks the parsed JSON and lists every problem at once, with the path of each
//! ("devices[keris-ii-origin].capabilities.dpi.stages: ..."), so one run shows everything wrong with a file. Only a
//! file without problems is turned into the typed model below; there an unknown key is an error too. Squire never
//! runs on half-valid data.
//!
//! Commands come in two shapes: a read is a get request (`12 xx`) with fixed bytes; a write has one or more
//! prefixes, and the capability that owns the prefix checks the rest of its bytes. Commands marked "confirmed" are
//! sent; "untested" ones (from a source, not checked on the device) too, writes only after the user accepted them
//! for the model; the rest exist for `--dry-run`.

mod check;

use std::fmt;

use serde::Deserialize;

pub use check::check;

use crate::capabilities::CapabilityParams;
use crate::hex;

/// The devices.json in the repository, built into the library.
pub const BUNDLED: &str = include_str!("../../../../../devices.json");

/// The schema version this code reads.
pub const SCHEMA: u64 = 1;

/// How many leading bytes of a write its reply echoes when the command does not say (`"echo"`).
pub const WRITE_ECHO: usize = 2;

/// devices.json could not be used; `problems` lists every reason, one per entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicesError {
    /// Each problem with its path in the file.
    pub problems: Vec<String>,
}

impl fmt::Display for DevicesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "devices.json: {}", self.problems.join("; "))
    }
}

impl std::error::Error for DevicesError {}

/// What a device is: chooses icons and wording only. The model id, not the kind, is a device's identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A keyboard.
    Keyboard,
    /// A mouse.
    Mouse,
    /// A game controller (battery level only so far).
    Gamepad,
}

impl Kind {
    /// The name used in devices.json and in output.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
            Kind::Gamepad => "gamepad",
        }
    }

    /// The word for it in sentences ("the controller is asleep").
    pub fn noun(self) -> &'static str {
        match self {
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
            Kind::Gamepad => "controller",
        }
    }
}

/// How a route reaches a device. The order of the variants is the order routes are tried in: the receivers first
/// (the shared Omni, then the model's own dongle), then the cable (a device on the cable answers `ff aa` on a
/// receiver), Bluetooth last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Connection {
    /// Through a receiver several devices share (report ID per device).
    Omni,
    /// Through the model's own USB dongle, which only it uses: unnumbered reports like the cable, or a receiver of its
    /// own with report IDs (the SpeedNova 8K).
    Dongle,
    /// On the USB cable (unnumbered reports).
    Wired,
    /// Paired directly: standard input collections only, battery level from GATT.
    Bluetooth,
}

impl Connection {
    /// The name used in devices.json and in output.
    pub fn as_str(self) -> &'static str {
        match self {
            Connection::Omni => "omni",
            Connection::Dongle => "dongle",
            Connection::Wired => "wired",
            Connection::Bluetooth => "bluetooth",
        }
    }
}

/// Whether a command may be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Approved by the owner and checked on the device: sent.
    Confirmed,
    /// Taken from a source (G-Helper) for a model nobody has checked with Squire: a read is sent, a write only after
    /// the user accepted untested writes for that model.
    Untested,
    /// Known, not yet approved: shown by `--dry-run`, never sent.
    Unconfirmed,
}

/// A receiver several devices are reached through.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receiver {
    id: String,
    name: String,
    #[serde(deserialize_with = "hex::de_pid")]
    pid: u16,
    /// USB interface of the vendor collection.
    interface: u8,
    /// Candidate total write sizes, report ID included, tried in order.
    report_lengths: Vec<usize>,
    /// The receiver's own read of the devices paired to it.
    pair_list: Option<PairList>,
}

/// A receiver's read of the devices paired to it (devices.json `receivers[].pair_list`), sent with the receiver's
/// own report ID.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairList {
    #[serde(deserialize_with = "hex::de_bytes")]
    bytes: Vec<u8>,
    #[serde(deserialize_with = "hex::de_byte")]
    report_id: u8,
    status: Status,
    #[allow(dead_code)] // the approval date documents the file; nothing reads it
    approved: Option<String>,
}

impl PairList {
    /// The bytes of the read.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The receiver's report ID it is sent with.
    pub fn report_id(&self) -> u8 {
        self.report_id
    }

    /// Whether it may be sent.
    pub fn is_confirmed(&self) -> bool {
        self.status == Status::Confirmed
    }
}

impl Receiver {
    /// Its id in devices.json ("rog-omni").
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// USB product id.
    pub fn pid(&self) -> u16 {
        self.pid
    }

    /// USB interface of the vendor collection.
    pub fn interface(&self) -> u8 {
        self.interface
    }

    /// Candidate total write sizes, report ID included, tried in order.
    pub fn report_lengths(&self) -> &[usize] {
        &self.report_lengths
    }

    /// The read of the devices paired to it, if it has one.
    pub fn pair_list(&self) -> Option<&PairList> {
        self.pair_list.as_ref()
    }
}

/// A route as written in devices.json; `Route` is the resolved form.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRoute {
    connection: Connection,
    receiver: Option<String>,
    #[serde(default, deserialize_with = "hex::de_opt_byte")]
    report_id: Option<u8>,
    #[serde(default, deserialize_with = "hex::de_opt_pid")]
    pid: Option<u16>,
    interface: Option<u8>,
    report_lengths: Option<Vec<usize>>,
    gatt_name: Option<String>,
    #[serde(default, deserialize_with = "hex::de_pids")]
    paired_pids: Vec<u16>,
}

/// One way to reach a device, with a receiver's pid, interface and lengths filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// How the route reaches the device.
    pub connection: Connection,
    /// USB product id: the receiver's on a receiver route.
    pub pid: u16,
    /// USB interface of the vendor collection; `None` on Bluetooth.
    pub interface: Option<u8>,
    /// The device's report ID on a receiver, or on a cable / dongle that numbers its reports (the Raikiri II's b0);
    /// `None` = unnumbered reports.
    pub report_id: Option<u8>,
    /// Candidate total write sizes, report ID included, tried in order; empty on Bluetooth.
    pub report_lengths: Vec<usize>,
    /// The receiver's id on a receiver route.
    pub receiver: Option<String>,
    /// The name the device advertises over Bluetooth.
    pub gatt_name: Option<String>,
    /// The pids the model shows in its receiver's pair list (receiver routes only; some models have two).
    pub paired_pids: Vec<u16>,
}

/// One command of a device: a read with fixed bytes, or a write known by its prefixes.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    name: String,
    #[serde(default, deserialize_with = "hex::de_opt_bytes")]
    bytes: Option<Vec<u8>>,
    #[serde(default)]
    write: bool,
    #[serde(default, deserialize_with = "hex::de_byte_lists")]
    prefixes: Vec<Vec<u8>>,
    /// How many leading bytes the reply echoes, where it differs from the default.
    echo: Option<usize>,
    /// The acknowledgement of a write the device does not echo (its first bytes).
    #[serde(default, deserialize_with = "hex::de_opt_bytes")]
    reply: Option<Vec<u8>>,
    status: Status,
    #[allow(dead_code)] // the approval date documents the file; nothing reads it
    approved: Option<String>,
    #[allow(dead_code)]
    note: Option<String>,
    /// Where an untested command comes from ("g-helper").
    source: Option<String>,
    /// The report that confirmed it on the device ("#123").
    confirmed_by: Option<String>,
}

impl Command {
    /// Its name in devices.json ("battery", "led").
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether it is a write (known by prefixes) rather than a read (fixed bytes).
    pub fn is_write(&self) -> bool {
        self.write
    }

    /// The bytes of a read; `None` for a write.
    pub fn bytes(&self) -> Option<&[u8]> {
        self.bytes.as_deref()
    }

    /// The prefixes of a write; empty for a read.
    pub fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    /// The acknowledgement of a write the device does not echo.
    pub fn reply(&self) -> Option<&[u8]> {
        self.reply.as_deref()
    }

    /// Whether it was checked on the device.
    pub fn is_confirmed(&self) -> bool {
        self.status == Status::Confirmed
    }

    /// Whether it comes from a source and was never checked on the device.
    pub fn is_untested(&self) -> bool {
        self.status == Status::Untested
    }

    /// Whether it may be sent: confirmed, or untested (a write only once accepted, see `Sessions`).
    pub fn is_sendable(&self) -> bool {
        matches!(self.status, Status::Confirmed | Status::Untested)
    }

    /// Where an untested command comes from.
    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    /// The user's report that confirmed it on the device ("#99"), for a command from a source.
    pub fn confirmed_by(&self) -> Option<&str> {
        self.confirmed_by.as_deref()
    }
}

/// Where a device's firmware updates are looked up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FirmwareSource {
    /// ASUS Gear Link.
    Gearlink,
}

/// devices.json `firmware_updates` of a device.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirmwareUpdates {
    source: FirmwareSource,
    #[serde(deserialize_with = "hex::de_pid")]
    pid: u16,
    receiver: Option<String>,
}

impl FirmwareUpdates {
    /// Where updates are looked up.
    pub fn source(&self) -> FirmwareSource {
        self.source
    }

    /// The device's cable pid: the only thing the request sends.
    pub fn pid(&self) -> u16 {
        self.pid
    }

    /// The receiver the device ships with, whose firmware the same answer lists.
    pub fn receiver(&self) -> Option<&str> {
        self.receiver.as_deref()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDevice {
    id: String,
    name: String,
    kind: Kind,
    routes: Vec<RawRoute>,
    commands: Vec<Command>,
    capabilities: CapabilityList,
    firmware_updates: Option<FirmwareUpdates>,
}

/// A device's capabilities in file order: the order decides ties and which capability's save command counts.
#[derive(Debug)]
struct CapabilityList(Vec<CapabilityParams>);

impl<'de> Deserialize<'de> for CapabilityList {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // serde_json keeps the file's key order (feature "preserve_order")
        let map = serde_json::Map::<String, serde_json::Value>::deserialize(d)?;
        map.into_iter()
            .map(|(name, value)| CapabilityParams::from_json(&name, value).map_err(serde::de::Error::custom))
            .collect::<Result<_, _>>()
            .map(CapabilityList)
    }
}

/// One device model.
#[derive(Debug)]
pub struct Device {
    id: String,
    name: String,
    kind: Kind,
    /// Resolved, in the order they are tried.
    routes: Vec<Route>,
    commands: Vec<Command>,
    capabilities: Vec<CapabilityParams>,
    firmware_updates: Option<FirmwareUpdates>,
}

impl Device {
    /// The model id ("keris-ii-origin"): keys every piece of state and UI.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Keyboard or mouse: icons and wording only.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Every capability's parameters, in file order.
    pub fn capabilities(&self) -> &[CapabilityParams] {
        &self.capabilities
    }

    /// One capability's parameters by its devices.json name.
    pub fn capability(&self, name: &str) -> Option<&CapabilityParams> {
        self.capabilities.iter().find(|c| c.name() == name)
    }

    /// Whether the model has this capability.
    pub fn has(&self, name: &str) -> bool {
        self.capability(name).is_some()
    }

    /// Every command, in file order.
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    /// One command by name.
    pub fn command(&self, name: &str) -> Option<&Command> {
        self.commands.iter().find(|c| c.name == name)
    }

    /// The bytes of a read command by name; `None` if there is no such read.
    pub fn read(&self, name: &str) -> Option<&[u8]> {
        self.command(name).filter(|c| !c.write).and_then(Command::bytes)
    }

    /// The prefixes of a write command by name; `None` if there is no such write.
    pub fn write_prefixes(&self, name: &str) -> Option<&[Vec<u8>]> {
        self.command(name).filter(|c| c.write).map(Command::prefixes)
    }

    /// (name, bytes) of the read commands in file order: the ones that may be sent (confirmed or untested) only,
    /// unless `sendable_only` is false.
    pub fn reads(&self, sendable_only: bool) -> Vec<(&str, &[u8])> {
        self.commands
            .iter()
            .filter(|c| !c.write && (c.is_sendable() || !sendable_only))
            .filter_map(|c| Some((c.name.as_str(), c.bytes()?)))
            .collect()
    }

    /// The prefixes of every confirmed write, in file order. A write is sent only if it starts with one of them.
    pub fn confirmed_write_prefixes(&self) -> Vec<Vec<u8>> {
        self.commands
            .iter()
            .filter(|c| c.write && c.is_confirmed())
            .flat_map(|c| c.prefixes.iter().cloned())
            .collect()
    }

    /// The prefixes of every write that may be sent (confirmed or untested), in file order: what the capabilities
    /// build. An untested one still needs the user's acceptance when it is sent.
    pub fn sendable_write_prefixes(&self) -> Vec<Vec<u8>> {
        self.commands
            .iter()
            .filter(|c| c.write && c.is_sendable())
            .flat_map(|c| c.prefixes.iter().cloned())
            .collect()
    }

    /// The command `bytes` are sent as: a read with these exact bytes, else the write with the longest prefix of
    /// them.
    pub fn command_of(&self, bytes: &[u8]) -> Option<&Command> {
        if let Some(read) = self.commands.iter().find(|c| !c.write && c.bytes() == Some(bytes)) {
            return Some(read);
        }
        self.commands
            .iter()
            .filter(|c| c.write)
            .filter_map(|c| {
                let longest = c.prefixes.iter().filter(|p| bytes.starts_with(p)).map(Vec::len).max()?;
                Some((longest, c))
            })
            .max_by_key(|(len, _)| *len)
            .map(|(_, c)| c)
    }

    /// Whether `bytes` are sent as an untested command.
    pub fn is_untested(&self, bytes: &[u8]) -> bool {
        self.command_of(bytes).is_some_and(Command::is_untested)
    }

    /// Whether any command of the model is untested.
    pub fn has_untested(&self) -> bool {
        self.commands.iter().any(Command::is_untested)
    }

    /// The first untested command that makes the model count as untested (windows' banner, README, `--models`): an
    /// untested write, or any untested command on a model with no confirmed one. A confirmed model with one new
    /// untested read is not untested: reading is safe.
    pub fn untested_by(&self) -> Option<&Command> {
        let any_confirmed = self.commands.iter().any(Command::is_confirmed);
        self.commands
            .iter()
            .find(|c| c.is_untested() && (c.is_write() || !any_confirmed))
    }

    /// How many leading bytes of `command` its reply echoes (and is matched on): the command's `"echo"`, else the
    /// whole read, or `WRITE_ECHO` for a write (found by its longest prefix), never more than the command.
    pub fn echo_length(&self, command: &[u8]) -> usize {
        if let Some(read) = self.commands.iter().find(|c| !c.write && c.bytes() == Some(command)) {
            return read.echo.unwrap_or(command.len());
        }
        let mut best: Option<&Command> = None;
        let mut length = 0;
        for c in self.commands.iter().filter(|c| c.write) {
            for prefix in &c.prefixes {
                if command.starts_with(prefix) && prefix.len() > length {
                    best = Some(c);
                    length = prefix.len();
                }
            }
        }
        best.and_then(|c| c.echo).unwrap_or(WRITE_ECHO).min(command.len())
    }

    /// The route over one connection, if the device has one.
    pub fn route(&self, connection: Connection) -> Option<&Route> {
        self.routes.iter().find(|r| r.connection == connection)
    }

    /// Every route, receiver ones resolved, in the order they are tried (receiver, cable, Bluetooth).
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    /// Where firmware updates are looked up, if anywhere.
    pub fn firmware_updates(&self) -> Option<&FirmwareUpdates> {
        self.firmware_updates.as_ref()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegistry {
    #[serde(rename = "$comment")]
    #[allow(dead_code)]
    comment: Option<Vec<String>>,
    #[allow(dead_code)] // the checker has refused any other schema
    schema: u64,
    #[serde(deserialize_with = "hex::de_pid")]
    vendor_id: u16,
    receivers: Vec<Receiver>,
    devices: Vec<RawDevice>,
}

/// Every device model of a devices.json.
#[derive(Debug)]
pub struct Registry {
    vendor_id: u16,
    receivers: Vec<Receiver>,
    devices: Vec<Device>,
}

impl Registry {
    /// The devices.json built into the library. It is checked by the tests, so this does not fail in a release.
    pub fn bundled() -> Result<Self, DevicesError> {
        Self::from_json(BUNDLED)
    }

    /// Parse and check a devices.json; the error lists every problem.
    pub fn from_json(text: &str) -> Result<Self, DevicesError> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| DevicesError {
            problems: vec![format!("not JSON: {e}")],
        })?;
        Self::from_value(value)
    }

    /// Check a parsed devices.json and build the model; the error lists every problem. The JSON keeps the file's
    /// key order, so the capabilities keep theirs.
    pub fn from_value(value: serde_json::Value) -> Result<Self, DevicesError> {
        let problems = check(&value);
        if !problems.is_empty() {
            return Err(DevicesError { problems });
        }
        let raw: RawRegistry = serde_json::from_value(value).map_err(|e| DevicesError {
            problems: vec![e.to_string()],
        })?;
        let devices = raw
            .devices
            .into_iter()
            .map(|d| resolve(d, &raw.receivers))
            .collect::<Result<_, _>>()
            .map_err(|problem| DevicesError {
                problems: vec![problem],
            })?;
        Ok(Registry {
            vendor_id: raw.vendor_id,
            receivers: raw.receivers,
            devices,
        })
    }

    /// The USB vendor id every device and receiver shares.
    pub fn vendor_id(&self) -> u16 {
        self.vendor_id
    }

    /// The receivers, in file order.
    pub fn receivers(&self) -> &[Receiver] {
        &self.receivers
    }

    /// One receiver by id.
    pub fn receiver(&self, id: &str) -> Option<&Receiver> {
        self.receivers.iter().find(|r| r.id == id)
    }

    /// The device models, in file order (the order of output and of the menu).
    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    /// One model by id.
    pub fn by_id(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }
}

/// The typed device with its receiver routes filled in and sorted into the order they are tried.
fn resolve(raw: RawDevice, receivers: &[Receiver]) -> Result<Device, String> {
    let mut routes = Vec::new();
    for r in raw.routes {
        let route = match &r.receiver {
            Some(id) => {
                let receiver = receivers
                    .iter()
                    .find(|x| &x.id == id)
                    .ok_or_else(|| format!("devices[{}]: no receiver {id:?}", raw.id))?;
                Route {
                    connection: r.connection,
                    pid: receiver.pid,
                    interface: Some(receiver.interface),
                    report_id: r.report_id,
                    report_lengths: receiver.report_lengths.clone(),
                    receiver: Some(id.clone()),
                    gatt_name: None,
                    paired_pids: r.paired_pids,
                }
            }
            None => Route {
                connection: r.connection,
                pid: r
                    .pid
                    .ok_or_else(|| format!("devices[{}]: a route without a pid", raw.id))?,
                interface: r.interface,
                report_id: r.report_id,
                report_lengths: r.report_lengths.unwrap_or_default(),
                receiver: None,
                gatt_name: r.gatt_name,
                paired_pids: Vec::new(),
            },
        };
        routes.push(route);
    }
    routes.sort_by_key(|r| r.connection); // stable: equal connections are refused by the checker anyway
    Ok(Device {
        id: raw.id,
        name: raw.name,
        kind: raw.kind,
        routes,
        commands: raw.commands,
        capabilities: raw.capabilities.0,
        firmware_updates: raw.firmware_updates,
    })
}
