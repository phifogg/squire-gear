//! The OS layer without hardware: descriptors, a fake sysfs for hidraw, a pipe for reads, DMI and the lock
//! (DescriptorTests, HidrawBackendTests, HidrawDeviceTests and BoardReadTests of test_squire.py).

use std::path::PathBuf;

use squire_io::board::read_board;
use squire_io::descriptor::descriptor_collections;
use squire_io::lock::DeviceLock;

const OMNI_IF2: &str = "0602ff0901a101850109027508953f150026ff00810209037508953f150026ff009102c00600ff0901a101850209\
027508953f150026ff00810209037508953f150026ff009102c00601ff0901a101850309027508953f150026ff00810209037508953f150026ff\
009102c0";
/// The Omni's boot keyboard: must never be opened.
const OMNI_IF0: &str = "05010906a10185010508150025011901290595057501910295017503910305071500250119e029e7750195088102\
7508950181010507150026ff0019002998750895068100c005010906a101850275019598150025010507190029988102c0";

fn bytes(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// A fresh empty folder for one test.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("squire-io-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn descriptors() {
    assert_eq!(
        descriptor_collections(&bytes(OMNI_IF2)),
        [(0xff02, 1), (0xff00, 1), (0xff01, 1)]
    );
    assert_eq!(descriptor_collections(&bytes(OMNI_IF0)), [(1, 6), (1, 6)]);
    // page ff00, usage 1, collection(app) { usage 2, collection(logical) {} }, end
    assert_eq!(
        descriptor_collections(&bytes("0600ff0901a1010902a102c0c0")),
        [(0xff00, 1)]
    );
    // usage 0x0001:0006 (4-byte), collection
    assert_eq!(descriptor_collections(&bytes("0b06000100a101c0")), [(1, 6)]);
    assert_eq!(descriptor_collections(&[0x06, 0x00]), []);
}

#[test]
fn board() {
    let dmi = temp_dir("dmi");
    let write = |files: &[(&str, &str)]| {
        for name in ["board_vendor", "board_name", "bios_version", "bios_date"] {
            let _ = std::fs::remove_file(dmi.join(name));
        }
        for (name, value) in files {
            std::fs::write(dmi.join(name), format!("{value}\n")).unwrap();
        }
    };
    write(&[
        ("board_vendor", "ASUSTeK COMPUTER INC."),
        ("board_name", "ROG STRIX B550-I GAMING"),
        ("bios_version", "3607"),
        ("bios_date", "03/18/2024"),
    ]);
    let board = read_board(&dmi).unwrap();
    assert_eq!(
        (board.vendor.as_str(), board.model.as_str()),
        ("ASUSTeK COMPUTER INC.", "ROG STRIX B550-I GAMING")
    );
    assert_eq!(board.bios(), "3607 (03/18/2024)");
    write(&[
        ("board_vendor", "Gigabyte Technology Co., Ltd."),
        ("board_name", "B550 AORUS"),
        ("bios_version", "F15"),
    ]);
    assert_eq!(read_board(&dmi), None);
    write(&[("board_vendor", "ASUSTeK COMPUTER INC.")]);
    assert_eq!(read_board(&dmi), None);
    write(&[
        ("board_vendor", "ASUSTeK COMPUTER INC."),
        ("board_name", "ROG STRIX B550-I GAMING"),
    ]);
    let board = read_board(&dmi).unwrap();
    assert_eq!(
        (board.bios_version.as_str(), board.bios_date.as_str(), board.bios()),
        ("", "", "unknown".into())
    );
    assert_eq!(read_board(&dmi.join("missing")), None);
    std::fs::remove_dir_all(dmi).unwrap();
}

#[test]
fn lock_is_taken_and_given_back() {
    let dir = temp_dir("lock");
    let path = dir.join("sub").join("squire-gear-device.lock");
    let first = DeviceLock::acquire(&path);
    assert!(first.is_held());
    let file = std::fs::File::open(&path).unwrap();
    assert!(file.try_lock().is_err()); // held by the first
    drop(first);
    assert!(file.try_lock().is_ok());
    drop(file);
    // an unusable path does not block the session: its folder would have to be made under a plain file (unusable on
    // every system; /proc is an ordinary, creatable folder on Windows)
    let file_as_dir = dir.join("plain-file");
    std::fs::write(&file_as_dir, "").unwrap();
    assert!(!DeviceLock::acquire(&file_as_dir.join("squire-gear-device.lock")).is_held());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os = "linux")]
mod hidraw {
    use std::num::NonZeroU32;
    use std::os::unix::fs::symlink;

    use super::*;
    use squire_core::transport::{enumerate_paths, HidDevice, OpenError, Transport};
    use squire_io::hidraw::{Hidraw, HidrawDevice};
    use squire_io::SystemTransport;

    const VID: u16 = 0x0b05;

    struct Sysfs {
        root: PathBuf,
    }

    impl Sysfs {
        fn new(name: &str) -> Self {
            Sysfs { root: temp_dir(name) }
        }

        fn add(&self, n: u32, pid: u16, iface: u8, descriptor: &[u8], vid: u16) {
            let usb_iface = self.root.join("usb").join(format!("1-1:1.{iface}-{n}"));
            let hid_dev = usb_iface.join(format!("0003:{vid:04X}:{pid:04X}.{n:04X}"));
            std::fs::create_dir_all(&hid_dev).unwrap();
            std::fs::write(usb_iface.join("bInterfaceNumber"), format!("{iface:02x}\n")).unwrap();
            std::fs::write(
                hid_dev.join("uevent"),
                format!("DRIVER=hid-generic\nHID_ID=0003:0000{vid:04X}:0000{pid:04X}\nHID_NAME=Test {pid:04x}\n"),
            )
            .unwrap();
            std::fs::write(hid_dev.join("report_descriptor"), descriptor).unwrap();
            let node = self.root.join("sys").join(format!("hidraw{n}"));
            std::fs::create_dir_all(&node).unwrap();
            symlink(&hid_dev, node.join("device")).unwrap();
        }

        fn backend(&self) -> Hidraw {
            Hidraw::at(&self.root.join("sys"), &self.root.join("dev"))
        }

        fn path(&self, n: u32) -> String {
            self.root
                .join("dev")
                .join(format!("hidraw{n}"))
                .to_string_lossy()
                .into_owned()
        }
    }

    impl Drop for Sysfs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn sysfs(name: &str) -> Sysfs {
        let s = Sysfs::new(name);
        s.add(7, 0x1ace, 0, &bytes(OMNI_IF0), VID);
        s.add(9, 0x1ace, 2, &bytes(OMNI_IF2), VID);
        s.add(12, 0x1c0c, 0, &bytes("05010902a101c00601ff0901a101c0"), VID); // mixed
        s.add(3, 0x1939, 2, &bytes("0672ff09a1a101c0"), VID);
        s.add(1, 0x12e0, 3, &bytes(OMNI_IF2), 0x1038);
        s
    }

    #[test]
    fn enumerate_filters_by_vid_pid_and_reads_interface() {
        let s = sysfs("enumerate");
        let backend = s.backend();
        let infos = backend.enumerate(VID, 0x1ace);
        let got: Vec<_> = infos.iter().map(|i| (i.path.clone(), i.interface)).collect();
        assert_eq!(got, [(s.path(7), Some(0)), (s.path(9), Some(2))]);
        let listed = backend.list(VID);
        assert_eq!(listed.len(), 4); // not the SteelSeries node
        assert_eq!(listed[0].product_id, 0x1939); // node order: hidraw3 first
        assert_eq!(listed[2].collections, Some(vec![(0xff02, 1), (0xff00, 1), (0xff01, 1)]));
        assert_eq!(listed[2].name, "Test 1ace");
    }

    #[test]
    fn only_pure_vendor_nodes_are_opened() {
        let s = sysfs("vendor");
        let backend = s.backend();
        assert_eq!(enumerate_paths(&backend, VID, 0x1ace, Some(2)), [s.path(9)]);
        // interface mixing mouse input and a vendor collection: never opened
        assert!(enumerate_paths(&backend, VID, 0x1c0c, Some(0)).is_empty());
    }

    #[test]
    fn missing_node_is_not_a_permission_error() {
        let s = sysfs("open");
        match s.backend().open(&s.path(9)) {
            Err(OpenError::Other(text)) => {
                assert_eq!(text, format!("[Errno 2] No such file or directory: '{}'", s.path(9)))
            }
            _ => panic!("opened a missing node"),
        }
    }

    #[test]
    fn reads_one_report_or_times_out() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        let file = std::fs::File::from(std::os::fd::OwnedFd::from(reader));
        let mut dev = HidrawDevice::from_file(file);
        let ms = |n| NonZeroU32::new(n).unwrap();
        std::io::Write::write_all(&mut writer, &[0x02, 0x12, 0x01]).unwrap();
        assert_eq!(dev.read(ms(50)).unwrap(), [0x02, 0x12, 0x01]);
        let start = std::time::Instant::now();
        assert_eq!(dev.read(ms(10)).unwrap(), Vec::<u8>::new());
        assert!(start.elapsed() >= std::time::Duration::from_millis(10));
    }
}
