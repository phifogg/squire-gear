//! What the tray asks of Windows: the Run entry (launch at login), the taskbar's light / dark setting, one instance,
//! toasts under Squire's own name, the settings window's program, a message box and the local time. Registry access is HKCU only (no admin), but for
//! Windows' own build number.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, WAIT_OBJECT_0};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, OpenMutexW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, MessageBoxW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND,
};

/// The app's identity: the Linux desktop entry's id, also the toasts' AppUserModelID.
pub const APP_ID: &str = "io.github.phifogg.Squire";
/// The Run entry's name.
const RUN_VALUE: &str = "Squire";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn reg_string(key: &str, value: &str) -> Option<String> {
    reg_string_in(HKEY_CURRENT_USER, key, value)
}

fn reg_string_in(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (key, value) = (wide(key), wide(value));
    let mut size = 0u32;
    // SAFETY: NUL-terminated names; a null buffer asks for the size in bytes.
    let r = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        )
    };
    if r != ERROR_SUCCESS || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; size as usize / 2];
    // SAFETY: `buf` holds `size` bytes.
    let r = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

fn set_reg_string(key: &str, value: &str, data: &str) -> bool {
    let (key, value, data) = (wide(key), wide(value), wide(data));
    // SAFETY: NUL-terminated strings; the size is the data's in bytes, the NUL included.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        ) == ERROR_SUCCESS
    }
}

/// The Run entry's command for `exe`: the quoted path.
pub fn run_command(exe: &std::path::Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Whether the Run entry exists.
pub fn launch_at_login() -> bool {
    reg_string(RUN_KEY, RUN_VALUE).is_some()
}

/// Add or remove the Run entry; true when that worked.
pub fn set_launch_at_login(enabled: bool, exe: &std::path::Path) -> bool {
    if enabled {
        return set_reg_string(RUN_KEY, RUN_VALUE, &run_command(exe));
    }
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    // SAFETY: NUL-terminated names.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) == ERROR_SUCCESS }
}

/// An existing Run entry pointing elsewhere (the exe was moved or unzipped anew) is pointed at `exe`.
pub fn refresh_launch_at_login(exe: &std::path::Path) {
    if reg_string(RUN_KEY, RUN_VALUE).is_some_and(|c| c != run_command(exe)) {
        set_launch_at_login(true, exe);
    }
}

/// Whether the taskbar is light ("Choose your default Windows mode": Light). Dark when unknown (Windows' default).
pub fn light_taskbar() -> bool {
    let (key, value) = (wide(PERSONALIZE_KEY), wide("SystemUsesLightTheme"));
    let (mut data, mut size) = (0u32, 4u32);
    // SAFETY: a DWORD buffer with its size.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    r == ERROR_SUCCESS && data == 1
}

/// The running tray's mutex: it exists as long as the tray's process.
fn tray_mutex() -> String {
    format!("Local\\{APP_ID}.tray")
}

/// The event `squire-tray --quit` sets.
fn quit_event() -> String {
    format!("Local\\{APP_ID}.tray.quit")
}

/// Call `quit` once another process asks this tray to end (`quit_running`).
pub fn on_quit_request(quit: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let name = wide(&quit_event());
        // SAFETY: a NUL-terminated name; an auto-reset event, never closed (it lives as long as the tray).
        let asked = unsafe {
            let event = CreateEventW(null(), 0, 0, name.as_ptr());
            !event.is_null() && WaitForSingleObject(event, INFINITE) == WAIT_OBJECT_0
        };
        if asked {
            quit();
        }
    });
}

/// Whether a tray runs in this user session.
fn tray_runs() -> bool {
    let name = wide(&tray_mutex());
    // SAFETY: a NUL-terminated name; the handle is closed at once, so it does not keep the mutex alive.
    unsafe {
        let mutex = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr());
        !mutex.is_null() && CloseHandle(mutex) != 0
    }
}

/// End the running tray and wait until its process is gone; true when none runs (any more).
pub fn quit_running() -> bool {
    let name = wide(&quit_event());
    // asked again on every turn: a tray that is just starting may not have its event yet
    for _ in 0..100 {
        if !tray_runs() {
            return true;
        }
        // SAFETY: a NUL-terminated name; the handle is checked and closed.
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
            if !event.is_null() {
                SetEvent(event);
                CloseHandle(event);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// True for the first tray of this user session, false when one already runs. The mutex lives until the process
/// ends.
pub fn first_instance() -> bool {
    let name = wide(&tray_mutex());
    // SAFETY: a NUL-terminated name; the handle is deliberately never closed.
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    // SAFETY: reads this thread's last error, set by CreateMutexW.
    !handle.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

/// The settings window's program, next to the tray's.
const SETTINGS_EXE: &str = "squire-settings.exe";
/// Windows 11's first build. The window attaches the Windows App Runtime with functions Windows 10 does not have,
/// so there the program would not even load.
const WINDOWS_11: u32 = 22000;

/// Windows' build number.
fn windows_build() -> Option<u32> {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    reg_string_in(HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber")?
        .parse()
        .ok()
}

/// Start the settings window (one already open comes to the front by itself). `Err`: what to tell the user. A missing
/// Windows App Runtime is not checked here: the program says so and offers Microsoft's download page.
pub fn open_settings(tray: &std::path::Path) -> Result<(), String> {
    if windows_build().is_some_and(|b| b < WINDOWS_11) {
        return Err("The settings window needs Windows 11. The tray and squire.exe work on Windows 10 too.".into());
    }
    let exe = tray.with_file_name(SETTINGS_EXE);
    if !exe.exists() {
        return Err(format!(
            "{SETTINGS_EXE} is missing. It belongs in the same folder as squire-tray.exe:\n{}",
            tray.parent().unwrap_or(tray).display()
        ));
    }
    let child = std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("The settings window could not start: {e}"))?;
    // the click was the tray's, so the window (or the open one it raises) needs leave to come to the front
    // SAFETY: plain Win32 call; failing only leaves the window behind others.
    unsafe { AllowSetForegroundWindow(child.id()) };
    Ok(())
}

/// A modal message box; returns when it is closed.
pub fn alert(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    // SAFETY: NUL-terminated strings that outlive the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
        )
    };
}

/// A modal message box on its own thread, so the tray keeps answering.
pub fn message_box(title: &str, text: &str) {
    let (title, text) = (title.to_owned(), text.to_owned());
    std::thread::spawn(move || alert(&title, &text));
}

/// The local time as `HH:MM:SS`.
pub fn local_time() -> String {
    // SAFETY: GetLocalTime fills the struct.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

/// Toasts. An unpackaged program shows them under an AppUserModelID registered in HKCU (display name "Squire");
/// without it Windows refuses or shows another app's name.
pub mod toast {
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

    use super::{set_reg_string, APP_ID};

    /// Register Squire's AppUserModelID (HKCU, no admin); once per start is enough.
    pub fn register() -> bool {
        let key = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
        set_reg_string(&key, "DisplayName", "Squire")
    }

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    /// Show a toast; `tag` replaces the one shown before under it (one per device). The thread must be
    /// initialised for COM (the tray's worker is).
    pub fn show(title: &str, body: &str, tag: &str) -> Result<(), String> {
        let xml = format!(
            "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
            escape(title),
            escape(body)
        );
        let run = || -> windows::core::Result<()> {
            let doc = XmlDocument::new()?;
            doc.LoadXml(&HSTRING::from(xml))?;
            let toast = ToastNotification::CreateToastNotification(&doc)?;
            toast.SetTag(&HSTRING::from(tag))?;
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
        };
        run().map_err(|e| e.message().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_without_its_program_say_so() {
        assert!(windows_build().is_some_and(|b| b >= 10240), "{:?}", windows_build());
        let folder = std::env::temp_dir().join("squire-no-such-folder");
        let text = open_settings(&folder.join("squire-tray.exe")).unwrap_err();
        // on a Windows Server 2019 or a Windows 10 the first answer is the version
        assert!(
            text.contains("is missing") || text.contains("needs Windows 11"),
            "{text}"
        );
    }
}
