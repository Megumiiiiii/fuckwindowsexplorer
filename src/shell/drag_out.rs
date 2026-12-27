//! Dragging files out of the window into browsers, chats and other programs.
//! The drag starts as an in-app one; once the pointer leaves the window it is
//! handed to Windows with the same data object Explorer would provide.

use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClientRect, GetCursorPos, PostMessageW, WindowFromPoint, GA_ROOT, WM_LBUTTONUP,
};

/// (window, what it is dragging)
static ARMED: Mutex<(isize, Vec<PathBuf>)> = Mutex::new((0, Vec::new()));
static HANDED_OVER: AtomicIsize = AtomicIsize::new(0);

/// What the current window's in-app drag is carrying; empty when there is none.
pub fn arm(paths: &[PathBuf]) {
    let window = super::frame::current();
    let mut armed = ARMED.lock().unwrap_or_else(|e| e.into_inner());
    if paths.is_empty() {
        if armed.0 == window {
            armed.1.clear();
        }
    } else if armed.0 != window || armed.1 != paths {
        *armed = (window, paths.to_vec());
    }
}

/// True once after Windows took over, so the in-app drag can be dropped.
pub fn take_handed_over() -> bool {
    let window = super::frame::current();
    HANDED_OVER
        .compare_exchange(window, 0, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

/// Call on mouse moves with the button held.
pub unsafe fn on_drag_move(hwnd: HWND) {
    let window = hwnd.0 as isize;
    let idle = ARMED
        .lock()
        .map_or(true, |a| a.0 != window || a.1.is_empty());
    if idle || pointer_inside(hwnd) {
        return;
    }
    let paths = std::mem::take(&mut ARMED.lock().unwrap_or_else(|e| e.into_inner()).1);
    HANDED_OVER.store(window, Ordering::SeqCst);
    let _ = ReleaseCapture();
    let _ = drag(hwnd, &paths);
    // Windows swallowed the button release; give it to the UI.
    let _ = PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), LPARAM(-1));
}

unsafe fn pointer_inside(hwnd: HWND) -> bool {
    let mut point = POINT::default();
    if GetCursorPos(&mut point).is_err() {
        return true;
    }
    // Another window on top counts as outside.
    if GetAncestor(WindowFromPoint(point), GA_ROOT) != hwnd {
        return false;
    }
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let _ = ScreenToClient(hwnd, &mut point);
    point.x >= 0 && point.y >= 0 && point.x < client.right && point.y < client.bottom
}

unsafe fn drag(hwnd: HWND, paths: &[PathBuf]) -> windows::core::Result<()> {
    let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
    for path in paths {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut id = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut id, 0, None).is_ok() {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    let result = SHCreateShellItemArrayFromIDLists(&ids)
        .and_then(|items| items.BindToHandler::<_, IDataObject>(None, &BHID_DataObject))
        .and_then(|data| {
            let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
            SHDoDragDrop(Some(hwnd), &data, None, allowed)
        });
    for id in ids {
        CoTaskMemFree(Some(id as *const _));
    }
    result.map(|_| ())
}
