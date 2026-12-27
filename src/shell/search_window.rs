//! Native show / hide / placement for the resident search window, plus its
//! autostart entry.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use eframe::egui;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    DefSubclassProc, ExtractIconW, SetWindowSubclass, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, DestroyMenu, FindWindowW, GetCursorPos,
    GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, RegisterWindowMessageW,
    SendMessageTimeoutW, SetForegroundWindow, SetWindowPos, ShowWindow, TrackPopupMenu,
    HWND_TOPMOST, MF_SEPARATOR, MF_STRING, SMTO_ABORTIFHUNG, SWP_NOSIZE, SW_SHOW, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COPYDATA, WM_LBUTTONUP, WM_RBUTTONUP,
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

/// Arguments of windows to open, from other starts and the tray.
static REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();
static TRAY_ON: AtomicBool = AtomicBool::new(false);
/// Whoever had the keyboard before the search took it.
static PREVIOUS: AtomicIsize = AtomicIsize::new(0);
/// Marks our WM_COPYDATA.
const OPEN: usize = 0x4657_4550;

pub fn take_requests() -> Vec<String> {
    std::mem::take(&mut REQUESTS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn request(arg: String) {
    REQUESTS.lock().unwrap_or_else(|e| e.into_inner()).push(arg);
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

fn open_explorer() {
    request(String::new());
}

/// Keep the window alive for Windows but off the screen. A cloaked window
/// still gets paint messages, which a hidden one does not.
unsafe fn cloak(hwnd: HWND, on: bool) {
    let value: i32 = on.into();
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &value as *const _ as *const _, 4);
}

/// If a copy is already running, let it open `arg` and return true. `None` is
/// a background start, which only needs to know someone is there.
pub fn hand_over(arg: Option<&str>) -> bool {
    if claim_single_instance() {
        return false;
    }
    let title = HSTRING::from(super::SEARCH_TITLE);
    // It may still be starting up.
    for _ in 0..30 {
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), &title) {
                let Some(arg) = arg else {
                    return true;
                };
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let wide: Vec<u16> = arg.encode_utf16().collect();
                let data = COPYDATASTRUCT {
                    dwData: OPEN,
                    cbData: (wide.len() * 2) as u32,
                    lpData: wide.as_ptr() as *mut _,
                };
                let mut reply = 0usize;
                SendMessageTimeoutW(
                    hwnd,
                    WM_COPYDATA,
                    WPARAM(0),
                    LPARAM(&data as *const _ as isize),
                    SMTO_ABORTIFHUNG,
                    3000,
                    Some(&mut reply),
                );
                if reply == 1 {
                    return true;
                }
                // An older version that cannot open windows: replace it.
                let _ = PostMessageW(Some(hwnd), QUIT, WPARAM(0), LPARAM(0));
                std::thread::sleep(std::time::Duration::from_millis(700));
                claim_single_instance();
                return false;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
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
    // Asked to leave: do not cut a copy in half.
    while crate::app::busy() {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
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
        WM_COPYDATA => {
            let data = &*(lp.0 as *const COPYDATASTRUCT);
            if data.dwData != OPEN {
                return LRESULT(0);
            }
            let len = data.cbData as usize / 2;
            let arg = if len == 0 {
                String::new()
            } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(data.lpData.cast(), len))
            };
            request(arg);
            LRESULT(1)
        }
        // The taskbar restarted and forgot its icons.
        m if m == TASKBAR_CREATED.load(Ordering::SeqCst) => {
            if TRAY_ON.load(Ordering::SeqCst) {
                add_tray_icon(hwnd);
            }
            LRESULT(0)
        }
        // Alt+F4 only puts it away.
        WM_CLOSE => {
            Window(hwnd.0 as isize).hide();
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
            cloak(hwnd, true);
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round as *const _ as *const _,
                std::mem::size_of_val(&round) as u32,
            );
        }
        let _ = CTX.set(cc.egui_ctx.clone());
        Some(Self(h.hwnd.get()))
    }

    /// Add or remove the tray icon.
    pub fn set_tray(self, on: bool) {
        TRAY_ON.store(on, Ordering::SeqCst);
        unsafe {
            if on {
                add_tray_icon(self.hwnd());
            } else {
                let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(self.hwnd()));
            }
        }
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
            cloak(self.hwnd(), true);
            // Give the keyboard back to where it was.
            let previous = PREVIOUS.swap(0, Ordering::SeqCst);
            if previous != 0 && GetForegroundWindow() == self.hwnd() {
                let _ = SetForegroundWindow(HWND(previous as *mut _));
            }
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
            let front = GetForegroundWindow();
            if front != hwnd {
                PREVIOUS.store(front.0 as isize, Ordering::SeqCst);
            }
            cloak(hwnd, false);
            let _ = ShowWindow(hwnd, SW_SHOW);
            // Pressing the hotkey grants us the right to take the foreground.
            let _ = SetForegroundWindow(hwnd);
        }
    }
}
