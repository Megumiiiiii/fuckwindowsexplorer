//! Native window frame with the title bar removed (tabs live there, like
//! Explorer) while keeping shadow, rounded corners, resize borders, snapping
//! and the Windows 11 snap-layout flyout on the maximise button.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::OnceLock;

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{MonitorFromRect, ScreenToClient, MONITOR_DEFAULTTONULL};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::placement::{self, Placement};

static MAX_RECT: [AtomicI32; 4] = [
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
];
static MAX_HOVER: AtomicBool = AtomicBool::new(false);
static PASTE_KEY: AtomicBool = AtomicBool::new(false);
static CLIPBOARD_CHANGED: AtomicBool = AtomicBool::new(true);
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// Set once the saved place is applied, so startup sizing is not recorded.
static RESTORED: AtomicBool = AtomicBool::new(false);

unsafe fn remember(hwnd: HWND) {
    if !RESTORED.load(Ordering::Relaxed) || IsIconic(hwnd).as_bool() {
        return;
    }
    let file = placement::file();
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return;
    }
    let now = Placement {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
        maximized: IsZoomed(hwnd).as_bool(),
    };
    // Maximised: keep the size to come back to.
    let now = match (now.maximized, placement::load(&file)) {
        (true, Some(last)) => Placement {
            maximized: true,
            ..last
        },
        _ => now,
    };
    let _ = placement::save(&file, now);
}

/// Put the window where the last one was, unless that screen is gone.
unsafe fn restore(hwnd: HWND, ctx: &egui::Context) {
    let Some(p) = placement::load(&placement::file()) else {
        return;
    };
    let rect = RECT {
        left: p.x,
        top: p.y,
        right: p.x + p.width,
        bottom: p.y + p.height,
    };
    if MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_invalid() {
        return;
    }
    // Twice: moving to a screen with other scaling resizes on the first try.
    for _ in 0..2 {
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(hwnd, None, p.x, p.y, p.width, p.height, flags);
    }
    if p.maximized {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
}

pub fn install(cc: &eframe::CreationContext<'_>) {
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(h.hwnd.get() as *mut _);
    let _ = CTX.set(cc.egui_ctx.clone());
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(proc_), 0x46_57_45, 0);
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const _,
            std::mem::size_of_val(&round) as u32,
        );
        let dark: i32 = super::system_dark_mode().into();
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            4,
        );
        let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(hwnd);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        restore(hwnd, &cc.egui_ctx);
        RESTORED.store(true, Ordering::Relaxed);
    }
}

/// Tell the hit test where the maximise button is (physical client pixels).
pub fn set_max_button_rect(r: [i32; 4]) {
    for (slot, v) in MAX_RECT.iter().zip(r) {
        slot.store(v, Ordering::Relaxed);
    }
}

pub fn max_button_hovered() -> bool {
    MAX_HOVER.load(Ordering::Relaxed)
}

/// winit swallows Ctrl+V when the clipboard holds no text, so watch the key.
pub fn take_paste_key() -> bool {
    PASTE_KEY.swap(false, Ordering::Relaxed)
}

pub fn take_clipboard_changed() -> bool {
    CLIPBOARD_CHANGED.swap(false, Ordering::Relaxed)
}

fn repaint() {
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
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
        // After a move or resize, and on the way out (snapping included).
        WM_EXITSIZEMOVE | WM_CLOSE => remember(hwnd),
        WM_SIZE if matches!(wp.0 as u32, SIZE_MAXIMIZED | SIZE_RESTORED) => {
            if IsWindowVisible(hwnd).as_bool() {
                remember(hwnd);
            }
        }
        WM_NCCALCSIZE if wp.0 != 0 => {
            let params = lp.0 as *mut NCCALCSIZE_PARAMS;
            let top = (*params).rgrc[0].top;
            let res = DefSubclassProc(hwnd, msg, wp, lp);
            (*params).rgrc[0].top = top;
            if IsZoomed(hwnd).as_bool() {
                let dpi = GetDpiForWindow(hwnd);
                (*params).rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                    + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            }
            return res;
        }
        WM_NCHITTEST => {
            let res = DefSubclassProc(hwnd, msg, wp, lp);
            if res.0 as u32 != HTCLIENT {
                return res;
            }
            let mut pt = POINT {
                x: (lp.0 & 0xFFFF) as i16 as i32,
                y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let border = 6 * GetDpiForWindow(hwnd) as i32 / 96;
            if pt.y < border && !IsZoomed(hwnd).as_bool() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let ht = if pt.x < border {
                    HTTOPLEFT
                } else if pt.x > rc.right - border {
                    HTTOPRIGHT
                } else {
                    HTTOP
                };
                return LRESULT(ht as isize);
            }
            let [l, t, r, b] = MAX_RECT.each_ref().map(|a| a.load(Ordering::Relaxed));
            if pt.x >= l && pt.x < r && pt.y >= t && pt.y < b {
                return LRESULT(HTMAXBUTTON as isize);
            }
            return res;
        }
        WM_NCMOUSEMOVE => {
            let over = wp.0 as u32 == HTMAXBUTTON;
            if MAX_HOVER.swap(over, Ordering::Relaxed) != over {
                repaint();
            }
            if over {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        // Left button held: a file drag may be leaving the window.
        WM_MOUSEMOVE if wp.0 & 1 != 0 => {
            MAX_HOVER.store(false, Ordering::Relaxed);
            super::drag_out::on_drag_move(hwnd);
        }
        WM_NCMOUSELEAVE | WM_MOUSEMOVE => {
            if MAX_HOVER.swap(false, Ordering::Relaxed) {
                repaint();
            }
        }
        WM_NCLBUTTONDOWN if wp.0 as u32 == HTMAXBUTTON => return LRESULT(0),
        WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => {
            let cmd = if IsZoomed(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_MAXIMIZE
            };
            let _ = ShowWindow(hwnd, cmd);
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            if ctrl && !alt && wp.0 == 'V' as usize {
                PASTE_KEY.store(true, Ordering::Relaxed);
                repaint();
            }
        }
        WM_CLIPBOARDUPDATE => {
            CLIPBOARD_CHANGED.store(true, Ordering::Relaxed);
            repaint();
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}
