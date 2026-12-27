//! "Show in folder" from browsers and other programs
//! (`SHOpenFolderAndSelectItems`).
//!
//! Windows opens the folder through the verb we took over, so the file to
//! highlight never reaches our command line. The shell then looks in its window
//! list for a window showing that folder and asks it to select the item. We
//! answer as one: an invisible window registered for the folder.
//!
//! The registration sequence (undocumented by Microsoft) follows rustyfiles'
//! `shell_window.rs`, MIT License, Copyright (c) 2026 Ozer Guzel (gelenmedya).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{
    implement, w, IUnknown, IUnknownImpl, Interface, Ref, Result, BOOL, BSTR, GUID, HRESULT,
    HSTRING, PCWSTR,
};
use windows::Win32::Foundation::{
    E_NOINTERFACE, E_NOTIMPL, HWND, LPARAM, RECT, SHANDLE_PTR, S_FALSE, VARIANT_BOOL,
    VARIANT_FALSE, VARIANT_TRUE, WPARAM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch, IDispatch_Impl,
    IServiceProvider, IServiceProvider_Impl, ITypeInfo, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO,
};
use windows::Win32::System::Ole::IOleWindow_Impl;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILCombine, ILCreateFromPathW, ILFree, ILGetSize, IShellBrowser, IShellView, IShellView_Impl,
    IShellWindows, IWebBrowserApp, IWebBrowserApp_Impl, IWebBrowser_Impl, SHGetNameFromIDList,
    SHParseDisplayName, ShellWindows, _SVGIO, FOLDERSETTINGS, SIGDN_FILESYSPATH,
    SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_BROWSER,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW, SetTimer,
    TranslateMessage, MSG, WINDOW_STYLE, WM_APP, WM_TIMER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// Posted to our window when an item arrives.
const PICKED: u32 = WM_APP + 1;

#[implement(IWebBrowserApp, IServiceProvider, IShellView)]
struct FolderWindow {
    hwnd: HWND,
    /// The folder's absolute ID list, as bytes.
    folder: Vec<u8>,
    picked: Arc<Mutex<Vec<PathBuf>>>,
}

fn not_impl<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}

#[allow(non_snake_case)]
impl IDispatch_Impl for FolderWindow_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        not_impl()
    }
    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        _: *const PCWSTR,
        _: u32,
        _: u32,
        _: *mut i32,
    ) -> Result<()> {
        not_impl()
    }
    fn Invoke(
        &self,
        _: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        _: *const DISPPARAMS,
        _: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> Result<()> {
        not_impl()
    }
}

#[allow(non_snake_case)]
impl IWebBrowser_Impl for FolderWindow_Impl {
    fn GoBack(&self) -> Result<()> {
        not_impl()
    }
    fn GoForward(&self) -> Result<()> {
        not_impl()
    }
    fn GoHome(&self) -> Result<()> {
        not_impl()
    }
    fn GoSearch(&self) -> Result<()> {
        not_impl()
    }
    fn Navigate(
        &self,
        _: &BSTR,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
    ) -> Result<()> {
        not_impl()
    }
    fn Refresh(&self) -> Result<()> {
        Ok(())
    }
    fn Refresh2(&self, _: *const VARIANT) -> Result<()> {
        Ok(())
    }
    fn Stop(&self) -> Result<()> {
        Ok(())
    }
    fn Application(&self) -> Result<IDispatch> {
        self.to_interface::<IWebBrowserApp>().cast()
    }
    fn Parent(&self) -> Result<IDispatch> {
        self.to_interface::<IWebBrowserApp>().cast()
    }
    fn Container(&self) -> Result<IDispatch> {
        not_impl()
    }
    /// The "document" is this same object, which answers IServiceProvider.
    fn Document(&self) -> Result<IDispatch> {
        self.to_interface::<IWebBrowserApp>().cast()
    }
    fn TopLevelContainer(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }
    fn Type(&self) -> Result<BSTR> {
        Ok(BSTR::from("File Folder"))
    }
    fn Left(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetLeft(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn Top(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetTop(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn Width(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetWidth(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn Height(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetHeight(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn LocationName(&self) -> Result<BSTR> {
        not_impl()
    }
    fn LocationURL(&self) -> Result<BSTR> {
        not_impl()
    }
    fn Busy(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
}

#[allow(non_snake_case)]
impl IWebBrowserApp_Impl for FolderWindow_Impl {
    fn Quit(&self) -> Result<()> {
        Ok(())
    }
    fn ClientToWindow(&self, _: *mut i32, _: *mut i32) -> Result<()> {
        not_impl()
    }
    fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> Result<()> {
        not_impl()
    }
    fn GetProperty(&self, _: &BSTR) -> Result<VARIANT> {
        not_impl()
    }
    fn Name(&self) -> Result<BSTR> {
        Ok(BSTR::from("fuckwindowsexplorer"))
    }
    fn HWND(&self) -> Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.hwnd.0 as isize))
    }
    fn FullName(&self) -> Result<BSTR> {
        not_impl()
    }
    fn Path(&self) -> Result<BSTR> {
        not_impl()
    }
    fn Visible(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }
    fn SetVisible(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
    fn StatusBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetStatusBar(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
    fn StatusText(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }
    fn SetStatusText(&self, _: &BSTR) -> Result<()> {
        Ok(())
    }
    fn ToolBar(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetToolBar(&self, _: i32) -> Result<()> {
        Ok(())
    }
    fn MenuBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetMenuBar(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
    fn FullScreen(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetFullScreen(&self, _: VARIANT_BOOL) -> Result<()> {
        Ok(())
    }
}

#[allow(non_snake_case)]
impl IServiceProvider_Impl for FolderWindow_Impl {
    /// Whatever service is named, hand out the view.
    fn QueryService(
        &self,
        _: *const GUID,
        riid: *const GUID,
        ppv: *mut *mut core::ffi::c_void,
    ) -> Result<()> {
        let view: IUnknown = self.to_interface::<IShellView>().cast()?;
        unsafe { view.query(riid, ppv).ok() }
    }
}

#[allow(non_snake_case)]
impl IOleWindow_Impl for FolderWindow_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.hwnd)
    }
    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        not_impl()
    }
}

#[allow(non_snake_case)]
impl IShellView_Impl for FolderWindow_Impl {
    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        S_FALSE
    }
    fn EnableModeless(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn UIActivate(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn Refresh(&self) -> Result<()> {
        Ok(())
    }
    fn CreateViewWindow(
        &self,
        _: Ref<IShellView>,
        _: *const FOLDERSETTINGS,
        _: Ref<IShellBrowser>,
        _: *const RECT,
    ) -> Result<HWND> {
        not_impl()
    }
    fn DestroyViewWindow(&self) -> Result<()> {
        Ok(())
    }
    fn GetCurrentInfo(&self) -> Result<FOLDERSETTINGS> {
        Ok(FOLDERSETTINGS::default())
    }
    fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> Result<()> {
        not_impl()
    }
    fn SaveViewState(&self) -> Result<()> {
        Ok(())
    }
    fn SelectItem(&self, item: *const ITEMIDLIST, flags: u32) -> Result<()> {
        let wanted = (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0) as u32;
        if item.is_null() || flags & wanted == 0 {
            return Ok(());
        }
        unsafe {
            let full = ILCombine(Some(self.folder.as_ptr().cast()), Some(item));
            if full.is_null() {
                return Ok(());
            }
            let name = SHGetNameFromIDList(full, SIGDN_FILESYSPATH);
            ILFree(Some(full));
            if let Ok(name) = name {
                if let Ok(path) = name.to_string() {
                    let mut picked = self.picked.lock().unwrap_or_else(|e| e.into_inner());
                    picked.push(path.into());
                    let _ = PostMessageW(Some(self.hwnd), PICKED, WPARAM(0), LPARAM(0));
                }
                CoTaskMemFree(Some(name.0 as *const _));
            }
        }
        Ok(())
    }
    fn GetItemObject(
        &self,
        _: &_SVGIO,
        _: *const GUID,
        ppv: *mut *mut core::ffi::c_void,
    ) -> Result<()> {
        if !ppv.is_null() {
            unsafe { *ppv = std::ptr::null_mut() };
        }
        Err(E_NOINTERFACE.into())
    }
}

/// Stand in for `folder` until the shell names the items to select (or `wait`
/// passes). Blocking: give it its own thread, as early as possible.
pub fn wait_for_select(folder: &Path, wait: Duration) -> Vec<PathBuf> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let picked = register_and_wait(folder, wait).unwrap_or_default();
        if init.is_ok() {
            CoUninitialize();
        }
        picked
    }
}

/// A folder has two ID list spellings and the shell only matches the one it
/// was asked with (browsers use `ILCreateFromPathW`), so register both.
unsafe fn id_lists(folder: &Path) -> Vec<Vec<u8>> {
    let name = HSTRING::from(folder.as_os_str());
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut take = |id: *mut ITEMIDLIST| {
        if !id.is_null() {
            let bytes = std::slice::from_raw_parts(id as *const u8, ILGetSize(Some(id)) as usize);
            if !out.iter().any(|o| o == bytes) {
                out.push(bytes.to_vec());
            }
            CoTaskMemFree(Some(id as *const _));
        }
    };
    let mut parsed = std::ptr::null_mut();
    if SHParseDisplayName(&name, None, &mut parsed, 0, None).is_ok() {
        take(parsed);
    }
    take(ILCreateFromPathW(&name));
    out
}

unsafe fn register_and_wait(folder: &Path, wait: Duration) -> Result<Vec<PathBuf>> {
    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
    let picked = Arc::new(Mutex::new(Vec::new()));
    let mut held = Vec::new();
    for bytes in id_lists(folder) {
        let location = InitVariantFromBuffer(bytes.as_ptr().cast(), bytes.len() as u32)?;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )?;
        let app: IWebBrowserApp = FolderWindow {
            hwnd,
            folder: bytes,
            picked: picked.clone(),
        }
        .into();
        let cookie = (|| -> Result<i32> {
            // The pending registration on this thread has to come first.
            let empty = VARIANT::default();
            windows.RegisterPending(GetCurrentThreadId() as i32, &location, &empty, SWC_BROWSER)?;
            let dispatch: IDispatch = app.cast()?;
            let cookie = windows.Register(&dispatch, hwnd.0 as isize as i32, SWC_BROWSER)?;
            windows.OnNavigate(cookie, &location)?;
            Ok(cookie)
        })();
        held.push((hwnd, app, cookie.ok()));
    }

    if let Some(&(main, _, _)) = held.iter().find(|h| h.2.is_some()) {
        SetTimer(Some(main), 1, wait.as_millis() as u32, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_TIMER && msg.hwnd == main {
                break;
            }
            if msg.message == PICKED {
                // Several files arrive one by one; stop shortly after the last.
                SetTimer(Some(main), 1, 300, None);
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    for (hwnd, _app, cookie) in held {
        if let Some(cookie) = cookie {
            let _ = windows.Revoke(cookie);
        }
        let _ = DestroyWindow(hwnd);
    }
    let out = std::mem::take(&mut *picked.lock().unwrap_or_else(|e| e.into_inner()));
    Ok(out)
}
