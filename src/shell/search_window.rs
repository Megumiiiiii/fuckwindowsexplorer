//! Native show / hide / placement for the resident search window, plus its
//! autostart entry.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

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
use windows::Win32::UI::Shell::{
    DefSubclassProc, ExtractIconW, SetWindowSubclass, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, FindWindowW, GetCursorPos, PostMessageW,
    RegisterWindowMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, TrackPopupMenu,
    HWND_TOPMOST, MF_SEPARATOR, MF_STRING, SWP_NOSIZE, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_LBUTTONUP, WM_RBUTTONUP,
};

const QUIT: u32 = WM_APP + 0x46;
const TRAY: u32 = WM_APP + 0x47;
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Set whenever the search is opened, so the UI starts a fresh query.
static SUMMONED: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

pub fn take_summoned() -> bool {
    SUMMONED.swap(false, Ordering::SeqCst)
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

/// The tray icon is what "X closes to the tray" leaves behind.
unsafe fn add_tray_icon(hwnd: HWND) {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = TRAY;
    if let Ok(exe) = std::env::current_exe() {
        let exe = HSTRING::from(exe.as_os_str());
        data.hIcon = ExtractIconW(None, &exe, 0);
    }
    let tip: Vec<u16> = "fuckwindowsexplorer (Alt+Space)".encode_utf16().collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    let _ = Shell_NotifyIconW(NIM_ADD, &data);
}

fn open_explorer() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
}

unsafe fn tray_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let _ = AppendMenuW(menu, MF_STRING, 1, w!("Open File Explorer"));
    let _ = AppendMenuW(menu, MF_STRING, 2, w!("Search\tAlt+Space"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, 3, w!("Quit"));
    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    // Without the foreground the menu would not close on an outside click.
    let _ = SetForegroundWindow(hwnd);
    let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
    let choice = TrackPopupMenu(menu, flags, at.x, at.y, None, hwnd, None);
    let _ = DestroyMenu(menu);
    match choice.0 {
        1 => open_explorer(),
        2 => Window(hwnd.0 as isize).toggle(),
        3 => quit(hwnd),
        _ => {}
    }
}

unsafe fn quit(hwnd: HWND) -> ! {
    let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd));
    std::process::exit(0)
}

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
        QUIT => quit(hwnd),
        TRAY => {
            match lp.0 as u32 {
                WM_LBUTTONUP => open_explorer(),
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        // The taskbar restarted and forgot its icons.
        m if m == TASKBAR_CREATED.load(Ordering::SeqCst) => {
            add_tray_icon(hwnd);
            LRESULT(0)
        }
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
            TASKBAR_CREATED.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::SeqCst,
            );
            let _ = SetWindowSubclass(hwnd, Some(proc_), 0x46_57_53, 0);
            add_tray_icon(hwnd);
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
        SUMMONED.store(true, Ordering::SeqCst);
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
