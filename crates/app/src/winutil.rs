//! Small Win32 helpers.

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        System::{
            Console::{ATTACH_PARENT_PROCESS, AttachConsole},
            Threading::CreateMutexW,
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                FindWindowW, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
                SetForegroundWindow, ShowWindow, WS_EX_TOPMOST,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut core::ffi::c_void)
}

/// Opens an https link in the default browser.
pub fn open_url(url: &str) -> bool {
    if !url.starts_with("https://") {
        return false;
    }
    let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    r.0 as isize > 32
}

pub fn is_topmost(h: isize) -> bool {
    unsafe { GetWindowLongPtrW(hwnd(h), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

pub fn is_visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() }
}

pub fn is_minimized(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)).as_bool() }
}

/// The window (or one of its child views) has the keyboard focus: it is the one in front.
pub fn is_foreground(h: isize) -> bool {
    unsafe { GetForegroundWindow() == hwnd(h) }
}

/// The work area (screen minus task bar) of the monitor a window is on, in physical pixels.
pub fn work_area(h: isize) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mon = MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return None;
        }
        let RECT { left, top, right, bottom } = mi.rcWork;
        Some((left, top, right, bottom))
    }
}

/// The app ID the installer puts on its Start menu shortcut. Using the same one ties the running
/// app to that shortcut, so the task bar groups them and media controls show "Duetport".
pub const APP_ID: &str = "com.crisptech.duetport";

pub fn set_app_id() -> bool {
    unsafe { windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)).is_ok() }
}

/// Shown when the WebView2 Runtime is missing; offers Microsoft's download page.
pub fn webview2_missing() {
    use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONWARNING, MB_YESNO, MessageBoxW};
    let text = "Duetport needs the Microsoft Edge WebView2 Runtime, which is not installed on this PC.\n\n\
                Open Microsoft's download page now? Install the \"Evergreen Bootstrapper\", then start Duetport again.";
    let r = unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Duetport"), MB_YESNO | MB_ICONWARNING) };
    if r == IDYES {
        open_url("https://developer.microsoft.com/microsoft-edge/webview2/");
    }
}

/// Lets `--help` and `--version` print when started from a console (the exe has no console).
pub fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Held for the process lifetime; a second Duetport brings the first one forward and exits.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// `None` when another instance already runs (it has been brought forward).
    pub fn acquire(name: &str) -> Option<SingleInstance> {
        unsafe {
            let h = CreateMutexW(None, true, &HSTRING::from(name)).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                if let Ok(other) = FindWindowW(PCWSTR::null(), w!("Duetport")) {
                    let _ = ShowWindow(other, SW_SHOW);
                    let _ = ShowWindow(other, SW_RESTORE);
                    let _ = SetForegroundWindow(other);
                }
                return None;
            }
            Some(SingleInstance(h))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
