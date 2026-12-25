//! Small Win32 helpers.

use windows::{
    Win32::{
        Foundation::{COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Dwm::DwmFlush,
        Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, GetPixel, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY, ScreenToClient,
            SelectObject, UpdateWindow,
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        System::{
            Console::{ATTACH_PARENT_PROCESS, AttachConsole},
            Threading::{CreateMutexW, GetPriorityClass, NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, FindWindowW, GA_ROOT, GUITHREADINFO, GWL_EXSTYLE, GetAncestor, GetClientRect, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW, GetWindowThreadProcessId,
                HWND_TOP, IMAGE_BITMAP, IsChild, IsIconic, IsWindowVisible, LWA_ALPHA, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
                WINDOW_STYLE, WS_CHILD, WS_EX_LAYERED, WS_EX_TOPMOST, WindowFromPoint,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use duetport_core::layout::Rect as PageRect;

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

/// The process runs at Windows' normal priority or could not be asked (`None`).
pub fn normal_priority(pid: u32) -> Option<bool> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let class = GetPriorityClass(h);
        let _ = CloseHandle(h);
        (class != 0).then_some(class == NORMAL_PRIORITY_CLASS.0)
    }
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

/// The keyboard is in this window or in one inside it (a web page's own window, also of another
/// process, counts).
pub fn has_focus_in(h: isize) -> bool {
    unsafe {
        let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        thread != 0 && GetGUIThreadInfo(thread, &mut g).is_ok() && (g.hwndFocus == hwnd(h) || IsChild(hwnd(h), g.hwndFocus).as_bool())
    }
}

/// The pointer is over this part of a window (its client area, physical pixels), and no other
/// program's window lies in between.
pub fn pointer_in(top: isize, r: PageRect) -> bool {
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_err() || GetAncestor(WindowFromPoint(p), GA_ROOT) != hwnd(top) {
            return false;
        }
        ScreenToClient(hwnd(top), &mut p).as_bool() && p.x >= r.x && p.y >= r.y && p.x < r.x + r.w as i32 && p.y < r.y + r.h as i32
    }
}

/// A picture of part of a window, shown right where that part is until it is dropped. Presses go
/// through it to the window itself.
pub struct Still {
    pub window: isize,
    pub part: PageRect,
    bitmap: HBITMAP,
}

/// What a window shows right now, web pages included, as Windows puts it together; without its
/// title bar and border.
pub struct Shot {
    dc: HDC,
    old: HGDIOBJ,
    whole: HBITMAP,
}

impl Shot {
    pub fn of(top: isize) -> Option<Shot> {
        const CLIENT_WITH_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(1 | 2);
        unsafe {
            let top = hwnd(top);
            let mut c = RECT::default();
            GetClientRect(top, &mut c).ok()?;
            let dc = GetDC(Some(top));
            let own = CreateCompatibleDC(Some(dc));
            let whole = CreateCompatibleBitmap(dc, c.right, c.bottom);
            let shot = Shot { dc: own, old: SelectObject(own, whole.into()), whole };
            ReleaseDC(Some(top), dc);
            PrintWindow(top, own, CLIENT_WITH_CONTENT).as_bool().then_some(shot)
        }
    }

    /// 0x00BBGGRR.
    pub fn at(&self, x: i32, y: i32) -> u32 {
        unsafe { GetPixel(self.dc, x, y).0 }
    }

    /// The colors just left and just right of a part (0xRRGGBB).
    pub fn sides(&self, r: PageRect) -> (u32, u32) {
        let rgb = |c: u32| (c & 0xff) << 16 | c & 0xff00 | (c >> 16) & 0xff;
        let y = r.y + r.h as i32 / 2;
        (rgb(self.at(r.x - 2, y)), rgb(self.at(r.x + r.w as i32 + 1, y)))
    }

    fn cut(&self, part: PageRect) -> Option<HBITMAP> {
        unsafe {
            let cut = CreateCompatibleDC(Some(self.dc));
            let bitmap = CreateCompatibleBitmap(self.dc, part.w as i32, part.h as i32);
            let old = SelectObject(cut, bitmap.into());
            let ok = BitBlt(cut, 0, 0, part.w as i32, part.h as i32, Some(self.dc), part.x, part.y, SRCCOPY).is_ok();
            SelectObject(cut, old);
            let _ = DeleteDC(cut);
            if !ok {
                let _ = DeleteObject(bitmap.into());
            }
            ok.then_some(bitmap)
        }
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.whole.into());
        }
    }
}

/// Waits until Windows has put on screen what was moved so far (one frame at most).
pub fn drawn() {
    unsafe {
        let _ = DwmFlush();
    }
}

impl Still {
    /// Shows this part of a window's picture right where it was.
    pub fn of(shot: &Shot, top: isize, part: PageRect) -> Option<Still> {
        const SS_BITMAP: u32 = 0x0e;
        const STM_SETIMAGE: u32 = 0x0172;
        unsafe {
            let bitmap = shot.cut(part)?;
            // Layered: a plain window's picture ends up below the web pages around it.
            let made = CreateWindowExW(WS_EX_LAYERED, w!("STATIC"), PCWSTR::null(), WS_CHILD | WINDOW_STYLE(SS_BITMAP), part.x, part.y, part.w as i32, part.h as i32, Some(hwnd(top)), None, None, None);
            let Ok(h) = made else {
                let _ = DeleteObject(bitmap.into());
                return None;
            };
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            SendMessageW(h, STM_SETIMAGE, Some(WPARAM(IMAGE_BITMAP.0 as usize)), Some(LPARAM(bitmap.0 as isize)));
            let _ = SetWindowPos(h, Some(HWND_TOP), part.x, part.y, part.w as i32, part.h as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = UpdateWindow(h);
            // On screen before the page moves away: else a frame shows with neither.
            drawn();
            Some(Still { window: h.0 as isize, part, bitmap })
        }
    }

    pub fn raise(&self) {
        unsafe {
            let _ = SetWindowPos(hwnd(self.window), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
    }

    /// For the self-test: of 400 points spread over the picture, how many the window really shows
    /// there now, and how many colors they have.
    pub fn seen(&self, top: isize) -> Option<(usize, usize)> {
        let now = Shot::of(top)?;
        unsafe {
            let m = CreateCompatibleDC(Some(now.dc));
            let old = SelectObject(m, self.bitmap.into());
            let mut colors = std::collections::HashSet::new();
            let same = (0..400)
                .filter(|i| {
                    let (x, y) = ((i % 20) * self.part.w as i32 / 20 + 7, (i / 20) * self.part.h as i32 / 20 + 7);
                    let want = GetPixel(m, x, y).0;
                    colors.insert(want);
                    want == now.at(self.part.x + x, self.part.y + y)
                })
                .count();
            SelectObject(m, old);
            let _ = DeleteDC(m);
            Some((same, colors.len()))
        }
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(hwnd(self.window));
            let _ = DeleteObject(self.bitmap.into());
        }
    }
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
