//! Native show / hide / placement for the resident search window, plus its
//! autostart entry.

use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
    HWND_TOPMOST, SWP_NOSIZE, SW_HIDE, SW_SHOW, WM_APP, WM_CLOSE,
};

const QUIT: u32 = WM_APP + 0x46;
static SHOWN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub struct Window(isize);

/// False when a search process is already running.
pub fn claim_single_instance() -> bool {
    unsafe {
        // The handle is intentionally never closed: it lives as long as we do.
        let handle = CreateMutexW(None, false, w!(r"Local\fuckwindowsexplorer-search"));
        handle.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Ask a running search process to exit.
pub fn quit_running() {
    let title = HSTRING::from(super::SEARCH_TITLE);
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), &title) {
            let _ = PostMessageW(Some(hwnd), QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn proc_(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        QUIT => std::process::exit(0),
        // Alt+F4 only puts it away.
        WM_CLOSE => {
            SHOWN.store(false, Ordering::SeqCst);
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

impl Window {
    pub fn install(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let RawWindowHandle::Win32(h) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(proc_), 0x46_57_53, 0);
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round as *const _ as *const _,
                std::mem::size_of_val(&round) as u32,
            );
        }
        Some(Self(h.hwnd.get()))
    }

    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }

    /// Whether the user has the search open.
    pub fn is_shown(self) -> bool {
        SHOWN.load(Ordering::SeqCst)
    }

    pub fn hide(self) {
        SHOWN.store(false, Ordering::SeqCst);
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_HIDE);
        }
    }

    /// Show centred near the top of the monitor under the mouse, or hide.
    pub fn toggle(self) {
        if self.is_shown() {
            return self.hide();
        }
        SHOWN.store(true, Ordering::SeqCst);
        unsafe {
            let hwnd = self.hwnd();
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let work: RECT = if GetMonitorInfoW(monitor, &mut info).as_bool() {
                info.rcWork
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                }
            };
            let width =
                (crate::ui::launcher_view::WIDTH * GetDpiForWindow(hwnd) as f32 / 96.0) as i32;
            let x = work.left + (work.right - work.left - width) / 2;
            let y = work.top + (work.bottom - work.top) / 5;
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE);
            let _ = ShowWindow(hwnd, SW_SHOW);
            // Pressing the hotkey grants us the right to take the foreground.
            let _ = SetForegroundWindow(hwnd);
        }
    }
}
