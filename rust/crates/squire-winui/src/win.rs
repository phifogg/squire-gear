//! What the window asks of Windows: one instance, a message box, its icon and `--screenshot`'s picture.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HWND, RECT, SYSTEMTIME};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetSystemMetrics, GetWindowRect, IsIconic, LoadImageW, MessageBoxW, SendMessageW, SetForegroundWindow,
    ShowWindow, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND,
    PW_RENDERFULLCONTENT, SM_CXICON, SM_CXSMICON, SW_RESTORE, SW_SHOWNORMAL, WM_SETICON,
};

/// Open `url` in the default browser (the device report's issue form).
pub fn open_url(url: &str) -> Result<(), String> {
    let (verb, file) = (wide("open"), wide(url));
    // SAFETY: NUL-terminated strings that outlive the call; no window, parameters or folder.
    let result = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // ShellExecuteW: a value above 32 is success
    if result as usize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecute failed ({})", result as usize))
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// True for the first settings window of this user session. The mutex lives until the process ends.
pub fn first_instance() -> bool {
    let name = wide("Local\\io.github.phifogg.Squire.settings");
    // SAFETY: a NUL-terminated name; the handle is deliberately never closed.
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    // SAFETY: reads this thread's last error, set by CreateMutexW.
    !handle.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

/// Bring the open window titled `title` to the front.
pub fn raise(title: &str) {
    let title = wide(title);
    // SAFETY: a NUL-terminated title; the handle is checked before use.
    unsafe {
        let window = FindWindowW(null(), title.as_ptr());
        if !window.is_null() {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }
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

/// Seconds since 1970 as local time, `YYYY-MM-DD HH:MM`; empty when that is no time.
pub fn local_stamp(seconds: f64) -> String {
    // FILETIME: 100 ns steps since 1601
    let ticks = (seconds + 11_644_473_600.0) * 1e7;
    if !(0.0..9e18).contains(&ticks) {
        return String::new();
    }
    let ticks = ticks as u64;
    let time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: plain structs in and out; null = this PC's time zone.
    unsafe {
        let (mut utc, mut t): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        if FileTimeToSystemTime(&time, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut t) == 0 {
            return String::new();
        }
        format!(
            "{}-{:02}-{:02} {:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
        )
    }
}

/// Whether `code` is windows-reactor's "the Windows App Runtime is not installed" (it has shown its own dialog then).
pub fn runtime_missing(code: i32) -> bool {
    code == 0x8067_0016_u32 as i32 // STATEREPOSITORY_E_DEPENDENCY_NOT_RESOLVED
}

/// Give the window the exe's icon (resource 1, rust/build/windows_resource.rs).
pub fn set_icon(window: isize) {
    // SAFETY: a live window of this thread; a missing resource gives a null icon, which is skipped.
    unsafe {
        let module = GetModuleHandleW(null());
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = GetSystemMetrics(metric);
            let icon = LoadImageW(
                module,
                std::ptr::without_provenance(1),
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            );
            if !icon.is_null() {
                SendMessageW(window as HWND, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}

/// The window as it looks now, without its invisible resize borders: BGRA rows, width, height.
pub fn capture(window: isize) -> Option<(Vec<u8>, u32, u32)> {
    let window = window as HWND;
    // SAFETY: every handle is released below; the buffers have the sizes given.
    unsafe {
        let (mut outer, mut frame): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        if GetWindowRect(window, &mut outer) == 0 {
            return None;
        }
        let size = std::mem::size_of::<RECT>() as u32;
        if DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut frame as *mut RECT).cast(),
            size,
        ) != 0
        {
            frame = outer;
        }
        let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bitmap);
        let printed = PrintWindow(window, dc, PW_RENDERFULLCONTENT) != 0;
        SelectObject(dc, old);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut data = vec![0u8; w as usize * h as usize * 4];
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            data.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        if !printed || lines == 0 {
            return None;
        }
        // cut to the visible frame
        let left = (frame.left - outer.left).clamp(0, w) as usize;
        let top = (frame.top - outer.top).clamp(0, h) as usize;
        let cw = ((frame.right - frame.left) as usize).min(w as usize - left);
        let ch = ((frame.bottom - frame.top) as usize).min(h as usize - top);
        let cut = (top..top + ch)
            .flat_map(|y| {
                let start = (y * w as usize + left) * 4;
                data[start..start + cw * 4].iter().copied()
            })
            .collect();
        Some((cut, cw as u32, ch as u32))
    }
}
