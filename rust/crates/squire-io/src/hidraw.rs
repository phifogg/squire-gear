//! Linux: `/dev/hidraw*` directly. Ubuntu's hidapi package uses libusb, which reports no usage pages and would
//! have to detach kernel drivers, so Squire reads each node's report descriptor itself. One entry per node (= one
//! USB interface), listed with its *lowest* top-level usage page: a node that mixes vendor and input collections
//! (the Omni's interface 3, a Bluetooth node) is never opened.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::num::NonZeroU32;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use squire_core::transport::{DeviceInfo, HidDevice, OpenError, Transport};

use crate::descriptor::descriptor_collections;
use crate::lock::{default_path, DeviceLock};
use crate::{os_error_text, Listed, SystemTransport};

/// The longest report Squire reads: 64 bytes plus the report ID.
const REPORT_SIZE: usize = 65;

/// The hidraw nodes under a sysfs and a dev folder (`/sys/class/hidraw`, `/dev`; tests pass their own).
pub struct Hidraw {
    sysfs: PathBuf,
    dev: PathBuf,
    lock: Option<PathBuf>,
}

/// One node as sysfs describes it.
struct Node {
    vendor_id: u16,
    product_id: u16,
    interface: i32,
    collections: Vec<(u16, u16)>,
    name: String,
    path: String,
}

impl Hidraw {
    /// The system's nodes, with the device lock.
    pub fn system() -> Self {
        Hidraw {
            sysfs: "/sys/class/hidraw".into(),
            dev: "/dev".into(),
            lock: Some(default_path()),
        }
    }

    /// Nodes under other folders, without a lock (tests).
    pub fn at(sysfs: &Path, dev: &Path) -> Self {
        Hidraw {
            sysfs: sysfs.into(),
            dev: dev.into(),
            lock: None,
        }
    }

    /// Every node of `vendor_id` (0 = any) and `product_id` (0 = any), in node order.
    fn nodes(&self, vendor_id: u16, product_id: u16) -> Vec<Node> {
        let mut names: Vec<(u32, String)> = std::fs::read_dir(&self.sysfs)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let number = name.strip_prefix("hidraw")?.parse().unwrap_or(0);
                Some((number, name))
            })
            .collect();
        names.sort();
        let mut nodes = Vec::new();
        for (_, name) in names {
            let device = self.sysfs.join(&name).join("device");
            let Ok(uevent) = std::fs::read_to_string(device.join("uevent")) else {
                continue;
            };
            let field = |key: &str| {
                uevent
                    .lines()
                    .find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.to_owned()))
            };
            let id = field("HID_ID").unwrap_or_else(|| "0:0:0".into());
            let parts: Vec<&str> = id.split(':').collect();
            let [_, v, p] = parts[..] else {
                continue;
            };
            let (Ok(v), Ok(p)) = (u32::from_str_radix(v, 16), u32::from_str_radix(p, 16)) else {
                continue;
            };
            let (Ok(v), Ok(p)) = (u16::try_from(v), u16::try_from(p)) else {
                continue;
            };
            if (vendor_id != 0 && v != vendor_id) || (product_id != 0 && p != product_id) {
                continue;
            }
            let Ok(descriptor) = std::fs::read(device.join("report_descriptor")) else {
                continue;
            };
            // the USB interface is the hid device's parent (the OS follows the device symlink first)
            let interface = std::fs::read_to_string(device.join("..").join("bInterfaceNumber"))
                .ok()
                .and_then(|t| i32::from_str_radix(t.trim(), 16).ok())
                .unwrap_or(-1);
            nodes.push(Node {
                vendor_id: v,
                product_id: p,
                interface,
                collections: descriptor_collections(&descriptor),
                name: field("HID_NAME").unwrap_or_default(),
                path: self.dev.join(&name).to_string_lossy().into_owned(),
            });
        }
        nodes
    }
}

impl Transport for Hidraw {
    fn enumerate(&self, vendor_id: u16, product_id: u16) -> Vec<DeviceInfo> {
        self.nodes(vendor_id, product_id)
            .into_iter()
            .map(|n| DeviceInfo {
                usage_page: n.collections.iter().map(|c| c.0).min().unwrap_or(0),
                path: n.path,
                vendor_id: n.vendor_id,
                product_id: n.product_id,
                interface: Some(n.interface),
            })
            .collect()
    }

    fn open(&self, path: &str) -> Result<Box<dyn HidDevice + '_>, OpenError> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map(|file| Box::new(HidrawDevice { file }) as Box<dyn HidDevice>)
            .map_err(|e| {
                let text = os_error_text(&e, path);
                if e.kind() == ErrorKind::PermissionDenied {
                    OpenError::PermissionDenied(text)
                } else {
                    OpenError::Other(text)
                }
            })
    }

    fn lock(&self) -> Box<dyn std::any::Any> {
        match &self.lock {
            Some(path) => Box::new(DeviceLock::acquire(path)),
            None => Box::new(()),
        }
    }
}

impl SystemTransport for Hidraw {
    fn list(&self, vendor_id: u16) -> Vec<Listed> {
        self.nodes(vendor_id, 0)
            .into_iter()
            .map(|n| Listed {
                product_id: n.product_id,
                interface: n.interface,
                usage_page: n.collections.iter().map(|c| c.0).min().unwrap_or(0),
                usage: n.collections.first().map_or(0, |c| c.1),
                collections: Some(n.collections),
                name: n.name,
                path: n.path,
            })
            .collect()
    }
}

/// An open hidraw node; closed when dropped.
pub struct HidrawDevice {
    file: File,
}

impl HidrawDevice {
    /// A node from an open file (tests use a pipe).
    pub fn from_file(file: File) -> Self {
        HidrawDevice { file }
    }
}

impl HidDevice for HidrawDevice {
    fn write(&mut self, data: &[u8]) -> Result<usize, String> {
        // first byte is the report ID, 0 for unnumbered reports (stripped by the kernel), like hidapi
        self.file.write(data).map_err(|e| e.to_string())
    }

    fn read(&mut self, timeout_ms: NonZeroU32) -> Result<Vec<u8>, String> {
        let mut poll = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let timeout = i32::try_from(timeout_ms.get()).unwrap_or(i32::MAX);
        // SAFETY: one valid pollfd for the duration of the call.
        let ready = unsafe { libc::poll(&mut poll, 1, timeout) };
        if ready < 0 {
            let e = std::io::Error::last_os_error();
            return if e.kind() == ErrorKind::Interrupted {
                Ok(Vec::new())
            } else {
                Err(e.to_string())
            };
        }
        if ready == 0 {
            return Ok(Vec::new());
        }
        let mut buf = [0u8; REPORT_SIZE];
        match self.file.read(&mut buf) {
            Ok(n) => Ok(buf[..n].to_vec()),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(Vec::new()),
            Err(e) => Err(e.to_string()),
        }
    }
}
