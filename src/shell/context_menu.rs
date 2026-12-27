//! "Show more options": the real classic shell context menu, including every
//! third-party extension. Runs on its own STA thread with a hidden owner
//! window so its modal loop never re-enters the UI event loop.

use std::cell::RefCell;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    DefSubclassProc, IContextMenu, IContextMenu2, IShellFolder, SHBindToParent, SHParseDisplayName,
    SetWindowSubclass, CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos,
    PeekMessageW, SetForegroundWindow, TrackPopupMenuEx, TranslateMessage, MSG, PM_REMOVE,
    SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_STYLE, WM_DRAWITEM, WM_INITMENUPOPUP,
    WM_MEASUREITEM, WS_EX_TOOLWINDOW, WS_POPUP,
};

thread_local! {
    static ACTIVE: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
}

unsafe extern "system" fn owner_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM) {
        let handled = ACTIVE.with(|a| {
            a.borrow()
                .as_ref()
                .is_some_and(|m| m.HandleMenuMsg(msg, wp, lp).is_ok())
        });
        if handled {
            return LRESULT(0);
        }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

/// Show the menu for `paths` (all in the same folder) at the mouse cursor.
pub fn show(paths: Vec<PathBuf>, on_done: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = run(&paths);
        ACTIVE.with(|a| a.borrow_mut().take());
        if init.is_ok() {
            CoUninitialize();
        }
        on_done();
    });
}

unsafe fn run(paths: &[PathBuf]) -> windows::core::Result<()> {
    let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
    for p in paths {
        let w: Vec<u16> = p
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut pidl = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).is_ok() {
            pidls.push(pidl);
        }
    }
    if pidls.is_empty() {
        return Ok(());
    }

    let mut folder: Option<IShellFolder> = None;
    let mut children: Vec<*const ITEMIDLIST> = Vec::new();
    for &pidl in &pidls {
        let mut child = std::ptr::null_mut();
        let parent: IShellFolder = SHBindToParent(pidl, Some(&mut child))?;
        folder.get_or_insert(parent);
        children.push(child);
    }
    let Some(folder) = folder else { return Ok(()) };

    let owner = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        windows::core::w!("STATIC"),
        PCWSTR::null(),
        WINDOW_STYLE(WS_POPUP.0),
        0,
        0,
        0,
        0,
        None,
        None,
        None,
        None,
    )?;
    let _ = SetWindowSubclass(owner, Some(owner_proc), 1, 0);

    let menu: IContextMenu = folder.GetUIObjectOf(owner, &children, None)?;
    let hmenu = CreatePopupMenu()?;
    menu.QueryContextMenu(hmenu, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE)
        .ok()?;
    ACTIVE.with(|a| *a.borrow_mut() = menu.cast().ok());

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(owner);
    let cmd = TrackPopupMenuEx(
        hmenu,
        (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
        pt.x,
        pt.y,
        owner,
        None,
    );
    if cmd.0 > 0 {
        let info = CMINVOKECOMMANDINFO {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd: owner,
            lpVerb: PCSTR((cmd.0 as usize - 1) as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = menu.InvokeCommand(&info);
        // Let dialogs started by the verb initialise before the owner dies.
        let start = std::time::Instant::now();
        let mut msg = MSG::default();
        while start.elapsed() < std::time::Duration::from_secs(2) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    let _ = DestroyMenu(hmenu);
    let _ = DestroyWindow(owner);
    for pidl in pidls {
        windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
    }
    Ok(())
}
