//! Own IOKit calls (objc2-io-kit). The rule this backend exists to test: one fresh IOHIDDevice per query.
//! IOKit keeps input-report callbacks per device object and unregistering does not remove them, so a device
//! object reused for a second query can call into the first query's freed context. Here the device object is a
//! local of `query`, created from the listed entry's service and released before the callback's context and
//! buffer are freed; nothing outside `query` can reach it.

use std::ffi::{c_void, CStr};
use std::ptr::NonNull;
use std::time::Instant;

use objc2_core_foundation::{
    kCFRunLoopDefaultMode, CFArray, CFDictionary, CFIndex, CFNumber, CFRetained, CFRunLoop, CFSet, CFString,
};
use objc2_io_kit::{
    kIOHIDDeviceUsagePageKey, kIOHIDDeviceUsagePairsKey, kIOHIDLocationIDKey, kIOHIDOptionsTypeNone,
    kIOHIDProductIDKey, kIOHIDProductKey, kIOHIDVendorIDKey, kIOReturnSuccess, IOHIDDevice, IOHIDManager,
    IOHIDReportType, IOReturn,
};

use crate::common::{Backend, Candidate, Target, MIN_VENDOR_PAGE, TIMEOUT, VENDOR_ID};

/// Largest input report of the known devices (64) plus one.
const REPORT_BUFFER: usize = 65;
/// Vendor pages of the receiver's and the cables' command collections; matched in the device list.
const VENDOR_PAGES: [i32; 3] = [0xff00, 0xff01, 0xff02];

pub struct IoKit;

fn key(k: &CStr) -> CFRetained<CFString> {
    CFString::from_str(k.to_str().expect("IOKit keys are ASCII"))
}

fn int_property(device: &IOHIDDevice, k: &CStr) -> Option<i64> {
    device.property(&key(k))?.downcast::<CFNumber>().ok()?.as_i64()
}

fn string_property(device: &IOHIDDevice, k: &CStr) -> Option<String> {
    Some(device.property(&key(k))?.downcast::<CFString>().ok()?.to_string())
}

/// Every usage page of the entry's top-level collections.
fn usage_pages(device: &IOHIDDevice) -> Vec<u32> {
    let Some(pairs) = device.property(&key(kIOHIDDeviceUsagePairsKey)) else {
        return Vec::new();
    };
    let Ok(pairs) = pairs.downcast::<CFArray>() else {
        return Vec::new();
    };
    // SAFETY: IOKit documents DeviceUsagePairs as an array of dictionaries with CFString keys and CFNumber values.
    let pairs = unsafe { pairs.cast_unchecked::<CFDictionary<CFString, CFNumber>>() };
    let page = key(kIOHIDDeviceUsagePageKey);
    pairs
        .iter()
        .filter_map(|d| d.get(&page)?.as_i64())
        .map(|p| p as u32)
        .collect()
}

impl Backend for IoKit {
    type Device = CFRetained<IOHIDDevice>;

    fn name(&self) -> &'static str {
        "iokit"
    }

    fn list(&mut self, log: &mut Vec<String>) -> Vec<Candidate<Self::Device>> {
        // The manager only lists; it is never opened.
        let manager = IOHIDManager::new(None, kIOHIDOptionsTypeNone);
        let (vendor_key, page_key) = (key(kIOHIDVendorIDKey), key(kIOHIDDeviceUsagePageKey));
        let vendor = CFNumber::new_i32(i32::from(VENDOR_ID));
        let matching: Vec<CFRetained<CFDictionary<CFString, CFNumber>>> = VENDOR_PAGES
            .iter()
            .map(|p| CFDictionary::from_slices(&[&*vendor_key, &*page_key], &[&*vendor, &*CFNumber::new_i32(*p)]))
            .collect();
        let matching = CFArray::from_retained_objects(&matching);
        // SAFETY: an array of matching dictionaries with CFString keys, as the function expects.
        unsafe { manager.set_device_matching_multiple(Some(matching.as_opaque())) };
        let Some(set) = manager.devices() else {
            return Vec::new();
        };
        let set: &CFSet = &set;
        let count = set.count() as usize;
        let mut values: Vec<*const c_void> = vec![std::ptr::null(); count];
        // SAFETY: `values` has room for `count` pointers; the set holds IOHIDDevice objects.
        unsafe { set.values(values.as_mut_ptr()) };
        values
            .into_iter()
            .filter_map(|v| {
                // SAFETY: a non-null IOHIDDevice from the set, retained here so it outlives the set.
                let device = unsafe { CFRetained::retain(NonNull::new(v as *mut IOHIDDevice)?) };
                let pid = int_property(&device, kIOHIDProductIDKey)? as u16;
                let pages = usage_pages(&device);
                let location = int_property(&device, kIOHIDLocationIDKey).unwrap_or(0);
                log.push(format!(
                    "device pid={pid:04x} name={} location={location:x} pages={pages:x?}",
                    string_property(&device, kIOHIDProductKey).unwrap_or_default()
                ));
                (!pages.is_empty() && pages.iter().all(|p| *p >= MIN_VENDOR_PAGE)).then(|| Candidate {
                    pid,
                    usb_interface: -1, // only used on Windows
                    interface: format!("{location:x}"),
                    label: format!("{location:x} {pages:x?}"),
                    device,
                })
            })
            .collect()
    }

    fn query(
        &mut self,
        listed: &Self::Device,
        target: &Target,
        done: &dyn Fn(&[Vec<u8>]) -> bool,
    ) -> Result<Vec<Vec<u8>>, String> {
        // Owned by this frame and freed only after `transact` returned, i.e. after its device object is gone.
        let mut inbox: Box<Vec<Vec<u8>>> = Box::default();
        let mut buffer = vec![0u8; REPORT_BUFFER].into_boxed_slice();
        let result = transact(listed, target, done, &mut inbox, &mut buffer);
        result.map(|()| *inbox)
    }
}

unsafe extern "C-unwind" fn on_report(
    context: *mut c_void,
    _result: IOReturn,
    _sender: *mut c_void,
    _kind: IOHIDReportType,
    _id: u32,
    report: NonNull<u8>,
    length: CFIndex,
) {
    // SAFETY: `context` is the inbox `query` registered; it lives until after the device object is released.
    let inbox = unsafe { &mut *(context as *mut Vec<Vec<u8>>) };
    // SAFETY: IOKit passes the registered buffer and the length of the report it wrote into it.
    inbox.push(unsafe { std::slice::from_raw_parts(report.as_ptr(), length as usize) }.to_vec());
}

fn transact(
    listed: &IOHIDDevice,
    target: &Target,
    done: &dyn Fn(&[Vec<u8>]) -> bool,
    inbox: &mut Vec<Vec<u8>>,
    buffer: &mut [u8],
) -> Result<(), String> {
    // A fresh object for this one query, never the listed one.
    let device = IOHIDDevice::new(None, listed.service()).ok_or("create failed")?;
    let opened = device.open(kIOHIDOptionsTypeNone);
    if opened != kIOReturnSuccess {
        return Err(format!("open failed 0x{opened:x}"));
    }
    let run_loop = CFRunLoop::current().ok_or("no run loop")?;
    // SAFETY: a constant CoreFoundation provides.
    let mode = unsafe { kCFRunLoopDefaultMode }.ok_or("no run loop mode")?;
    let context = inbox as *mut Vec<Vec<u8>> as *mut c_void;
    let buf = NonNull::new(buffer.as_mut_ptr()).expect("boxed slice");
    // SAFETY: buffer and context outlive the device object (owned by `query`, which releases them after this
    // function and the device are gone).
    unsafe {
        device.schedule_with_run_loop(&run_loop, mode);
        device.register_input_report_callback(buf, buffer.len() as CFIndex, Some(on_report), context);
    }
    let pump = |seconds: f64| CFRunLoop::run_in_mode(Some(mode), seconds, false);
    pump(0.01);
    inbox.clear(); // stale input from before the write

    // Unnumbered reports (cable): report ID 0, the leading 0 byte is not sent.
    let packet = target.packet();
    let (id, payload) = match target.report_id {
        Some(id) => (CFIndex::from(id), &packet[..]),
        None => (0, &packet[1..]),
    };
    // SAFETY: payload is a live slice of the given length.
    let written = unsafe {
        device.set_report(
            IOHIDReportType::Output,
            id,
            NonNull::new(payload.as_ptr() as *mut u8).unwrap(),
            payload.len() as CFIndex,
        )
    };
    if written == kIOReturnSuccess {
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline && !done(inbox) {
            pump(0.02);
        }
    }
    // Same order as hidapi's close; the object is released when `device` drops at the end of this function.
    unsafe {
        device.register_input_report_callback(buf, buffer.len() as CFIndex, None, context);
        device.unschedule_from_run_loop(&run_loop, mode);
    }
    device.close(kIOHIDOptionsTypeNone);
    if written != kIOReturnSuccess {
        return Err(format!("write failed 0x{written:x}"));
    }
    Ok(())
}
