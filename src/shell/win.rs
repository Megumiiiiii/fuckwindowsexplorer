//! Windows shell calls.

use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, POINT};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteKeyValueW, RegDeleteKeyW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    RegQueryInfoKeyW, RegSetKeyValueW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ,
    REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::{
    DragQueryFileW, FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
    SHGetFileInfoW, ShellExecuteExW, ShellExecuteW, DROPFILES, FOFX_ADDUNDORECORD,
    FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR, FOF_WANTNUKEWARNING, HDROP,
    SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHFILEINFOW, SHGFI_TYPENAME,
    SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, SW_SHOWNORMAL};

use super::{FileOp, FileOpKind};

const CF_HDROP: u32 = 15;

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Open a file, folder, exe, shortcut or URL with its default handler.
pub fn open(path: &Path) -> Result<(), String> {
    let file = wide(path.as_os_str());
    let dir = path.parent().map(|p| wide(p.as_os_str()));
    let dir_ptr = dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr()));
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR::null(),
            PCWSTR(file.as_ptr()),
            None,
            dir_ptr,
            SW_SHOWNORMAL,
        )
    };
    // Values <= 32 are errors; 1223 style user cancellation also lands here.
    if res.0 as usize > 32 {
        Ok(())
    } else {
        Err(format!("Windows could not open {}", path.display()))
    }
}

fn shell_verb(path: &Path, verb: &str) -> Result<(), String> {
    let verb = HSTRING::from(verb);
    let file = wide(path.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| e.message())
}

pub fn open_with(path: &Path) -> Result<(), String> {
    shell_verb(path, "openas")
}

pub fn open_properties(path: &Path) -> Result<(), String> {
    shell_verb(path, "properties")
}

fn drop_effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect")) }
}

unsafe fn global_from(bytes: &[u8]) -> Result<HGLOBAL, String> {
    let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.message())?;
    let p = GlobalLock(h) as *mut u8;
    if p.is_null() {
        return Err("Out of memory".into());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    let _ = GlobalUnlock(h);
    Ok(h)
}

/// Put files on the clipboard the way Explorer does, so copy/cut/paste
/// interoperates with Explorer and other apps.
pub fn clipboard_set_files(paths: &[PathBuf], cut: bool) -> Result<(), String> {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    let mut bytes = unsafe {
        std::slice::from_raw_parts(
            &header as *const DROPFILES as *const u8,
            std::mem::size_of::<DROPFILES>(),
        )
    }
    .to_vec();
    for p in paths {
        for unit in wide(p.as_os_str()) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&[0, 0]);
    let effect: u32 = if cut { 2 } else { 5 };

    unsafe {
        // SetClipboardData needs an owner window; we are called on its thread.
        OpenClipboard(Some(GetActiveWindow())).map_err(|e| e.message())?;
        let res = (|| {
            EmptyClipboard().map_err(|e| e.message())?;
            let drop = global_from(&bytes)?;
            SetClipboardData(CF_HDROP, Some(HANDLE(drop.0))).map_err(|e| e.message())?;
            let eff = global_from(&effect.to_le_bytes())?;
            SetClipboardData(drop_effect_format(), Some(HANDLE(eff.0))).map_err(|e| e.message())?;
            Ok(())
        })();
        let _ = CloseClipboard();
        res
    }
}

pub fn clipboard_files() -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        OpenClipboard(None).ok()?;
        let res = (|| {
            let handle = GetClipboardData(CF_HDROP).ok()?;
            let hdrop = HDROP(handle.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                paths.push(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])));
            }
            let mut cut = false;
            if let Ok(h) = GetClipboardData(drop_effect_format()) {
                let p = GlobalLock(HGLOBAL(h.0)) as *const u32;
                if !p.is_null() {
                    cut = p.read_unaligned() & 2 != 0;
                    let _ = GlobalUnlock(HGLOBAL(h.0));
                }
            }
            (!paths.is_empty()).then_some((paths, cut))
        })();
        let _ = CloseClipboard();
        res
    }
}

pub fn clipboard_has_files() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP).is_ok() }
}

pub fn clipboard_clear() {
    unsafe {
        if OpenClipboard(None).is_ok() {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}

pub(super) fn query_type_name(ext: &str, is_dir: bool) -> String {
    let fake = if is_dir {
        HSTRING::from("folder")
    } else {
        HSTRING::from(format!("file.{ext}"))
    };
    let attrs = if is_dir {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(fake.as_ptr()),
            attrs,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    };
    let len = info.szTypeName.iter().position(|&c| c == 0).unwrap_or(0);
    if ok != 0 && len > 0 {
        String::from_utf16_lossy(&info.szTypeName[..len])
    } else if is_dir {
        "File folder".into()
    } else {
        format!("{} File", ext.to_uppercase())
    }
}

pub fn system_dark_mode() -> bool {
    if let Ok(v) = std::env::var("FWE_THEME") {
        return v == "dark";
    }
    let mut value: u32 = 1;
    let mut size = 4u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            windows::core::w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    res.is_ok() && value == 0
}

/// Run a batch through IFileOperation: native progress and conflict dialogs,
/// Recycle Bin, UAC elevation. Blocks, so call it from a worker thread.
pub fn file_operation(kind: FileOpKind, ops: &[FileOp]) -> Result<(), String> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let res = run_file_operation(kind, ops);
        if init.is_ok() {
            CoUninitialize();
        }
        res
    }
}

unsafe fn item(path: &Path) -> windows::core::Result<IShellItem> {
    let w = wide(path.as_os_str());
    SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)
}

unsafe fn run_file_operation(kind: FileOpKind, ops: &[FileOp]) -> Result<(), String> {
    let msg = |e: windows::core::Error| e.message();
    let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(msg)?;
    let flags = match kind {
        FileOpKind::Recycle => {
            FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD | FOF_WANTNUKEWARNING
        }
        // No undo flag: Windows asks before a permanent delete.
        FileOpKind::Delete => FOF_WANTNUKEWARNING,
        _ => FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | FOF_NOCONFIRMMKDIR,
    };
    fo.SetOperationFlags(flags).map_err(msg)?;

    for op in ops {
        let src = item(&op.src).map_err(msg)?;
        match kind {
            FileOpKind::Copy | FileOpKind::Move => {
                let Some(dest) = &op.dest else { continue };
                let (Some(dir), Some(name)) = (dest.parent(), dest.file_name()) else {
                    continue;
                };
                let folder = item(dir).map_err(msg)?;
                let name = wide(name);
                if kind == FileOpKind::Copy {
                    fo.CopyItem(&src, &folder, PCWSTR(name.as_ptr()), None)
                        .map_err(msg)?;
                } else {
                    fo.MoveItem(&src, &folder, PCWSTR(name.as_ptr()), None)
                        .map_err(msg)?;
                }
            }
            FileOpKind::Recycle | FileOpKind::Delete => {
                fo.DeleteItem(&src, None).map_err(msg)?;
            }
        }
    }
    fo.PerformOperations().map_err(msg)?;
    if fo.GetAnyOperationsAborted().map_err(msg)?.as_bool() {
        return Err("Operation cancelled".into());
    }
    Ok(())
}

/// The user's own File Explorer view options, so we start out the same way.
pub fn explorer_prefs() -> super::ExplorerPrefs {
    let read = |name: PCWSTR| -> Option<u32> {
        let mut value = 0u32;
        let mut size = 4u32;
        let res = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                name,
                RRF_RT_REG_DWORD,
                None,
                Some(&mut value as *mut u32 as *mut _),
                Some(&mut size),
            )
        };
        res.is_ok().then_some(value)
    };
    let d = super::ExplorerPrefs::default();
    super::ExplorerPrefs {
        show_hidden: read(windows::core::w!("Hidden")).map_or(d.show_hidden, |v| v == 1),
        show_extensions: read(windows::core::w!("HideFileExt"))
            .map_or(d.show_extensions, |v| v == 0),
        compact: read(windows::core::w!("UseCompactMode")).map_or(d.compact, |v| v == 1),
        checkboxes: read(windows::core::w!("AutoCheckSelect")).map_or(d.checkboxes, |v| v == 1),
    }
}

/// Short date + short time in the user's locale, as the Date column shows it.
pub fn format_datetime(secs: i64) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::Globalization::{
        GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS,
    };
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    let ticks = (secs.max(0) as u64 + 11_644_473_600) * 10_000_000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let mut date = [0u16; 64];
    let mut time = [0u16; 64];
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err()
            || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err()
        {
            return String::new();
        }
        let d = GetDateFormatEx(
            PCWSTR::null(),
            DATE_SHORTDATE,
            Some(&local),
            PCWSTR::null(),
            Some(&mut date),
            PCWSTR::null(),
        );
        let t = GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            Some(&local),
            PCWSTR::null(),
            Some(&mut time),
        );
        format!(
            "{} {}",
            String::from_utf16_lossy(&date[..(d.max(1) - 1) as usize]),
            String::from_utf16_lossy(&time[..(t.max(1) - 1) as usize])
        )
    }
}

pub fn thousands_separator() -> char {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_STHOUSAND};
    let mut buf = [0u16; 8];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_STHOUSAND, Some(&mut buf)) };
    if n > 1 {
        char::from_u32(buf[0] as u32).unwrap_or(',')
    } else {
        ','
    }
}

/// Targets of the shortcuts in the Recent folder, newest first.
pub fn recent_files(limit: usize) -> Vec<PathBuf> {
    use windows::Win32::System::Com::{IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    let Some(dir) = dirs::config_dir().map(|d| d.join(r"Microsoft\Windows\Recent")) else {
        return Vec::new();
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut links: Vec<(std::time::SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    links.sort_by(|a, b| b.0.cmp(&a.0));

    let mut out = Vec::new();
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_ALL) {
            if let Ok(file) = link.cast::<IPersistFile>() {
                for (_, lnk) in links {
                    if out.len() >= limit {
                        break;
                    }
                    let w = wide(lnk.as_os_str());
                    if file.Load(PCWSTR(w.as_ptr()), STGM_READ).is_err() {
                        continue;
                    }
                    let mut buf = [0u16; 1024];
                    if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
                        continue;
                    }
                    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
                    let target = PathBuf::from(std::ffi::OsString::from_wide(&buf[..len]));
                    // Skip network targets: a dead share would stall the list.
                    if len > 0 && !target.starts_with(r"\\") && target.is_file() {
                        out.push(target);
                    }
                }
            }
        }
        if init.is_ok() {
            CoUninitialize();
        }
    }
    out
}

/// `HKCU\Software` for [`super::default_app`].
struct UserSoftware;

fn software(key: &str) -> HSTRING {
    HSTRING::from(format!(r"Software\{key}"))
}

impl super::default_app::Registry for UserSoftware {
    fn get(&self, key: &str, name: &str) -> Option<String> {
        let (key, name) = (software(key), HSTRING::from(name));
        let mut buf = [0u16; 2048];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let res = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        res.is_ok().then(|| {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
            String::from_utf16_lossy(&buf[..len])
        })
    }

    fn set(&mut self, key: &str, name: &str, data: &str) -> Result<(), String> {
        let (key, name) = (software(key), HSTRING::from(name));
        let data: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &key,
                &name,
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                (data.len() * 2) as u32,
            )
        };
        res.ok().map_err(|e| e.message())
    }

    fn delete_value(&mut self, key: &str, name: &str) {
        let (key, name) = (software(key), HSTRING::from(name));
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) };
    }

    fn delete_if_empty(&mut self, key: &str) {
        let key = software(key);
        let mut handle = HKEY::default();
        let (mut subkeys, mut values) = (1u32, 1u32);
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, &key, None, KEY_READ, &mut handle).is_err() {
                return;
            }
            let res = RegQueryInfoKeyW(
                handle,
                None,
                None,
                None,
                Some(&mut subkeys),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            );
            let _ = RegCloseKey(handle);
            if res.is_ok() && subkeys == 0 && values == 0 {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &key);
            }
        }
    }
}

/// Win+E and autostart point at the exe that is running: the installer is what
/// puts it somewhere stable, the app never copies itself around.
fn this_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Could not locate the program: {e}"))
}

fn notify_associations() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

pub fn set_default_explorer(on: bool) -> Result<(), String> {
    let mut reg = UserSoftware;
    let res = if on {
        let exe = this_exe()?;
        super::default_app::enable(&mut reg, &exe.to_string_lossy()).inspect_err(|_| {
            let _ = super::default_app::disable(&mut UserSoftware);
        })
    } else {
        super::default_app::disable(&mut reg)
    };
    notify_associations();
    res
}

pub fn is_default_explorer() -> bool {
    super::default_app::is_enabled(&UserSoftware)
}

const RUN_KEY: &str = r"Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "fuckwindowsexplorer search";

/// Start (or stop) the resident Alt+Space search, now and at every sign-in.
pub fn set_search_hotkey(on: bool) -> Result<(), String> {
    use super::default_app::Registry;
    let mut reg = UserSoftware;
    if on {
        let exe = this_exe()?;
        // Start it first: a blocked program must not be left in autostart.
        std::process::Command::new(&exe)
            .arg("--search")
            .spawn()
            .map_err(|e| format!("Could not start the search: {e}"))?;
        reg.set(
            RUN_KEY,
            RUN_VALUE,
            &format!("\"{}\" --search", exe.display()),
        )?;
    } else {
        reg.delete_value(RUN_KEY, RUN_VALUE);
        super::search_window::quit_running();
    }
    Ok(())
}

pub fn search_hotkey_enabled() -> bool {
    use super::default_app::Registry;
    UserSoftware.get(RUN_KEY, RUN_VALUE).is_some()
}

/// A string value anywhere in the merged class registrations.
fn classes_value(key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut buf = [0u16; 2048];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    (res.is_ok() && len > 0).then(|| String::from_utf16_lossy(&buf[..len]))
}

fn classes_subkeys(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut handle = HKEY::default();
    unsafe {
        let key = HSTRING::from(key);
        if RegOpenKeyExW(HKEY_CLASSES_ROOT, &key, None, KEY_READ, &mut handle).is_err() {
            return out;
        }
        for index in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let res = RegEnumKeyExW(
                handle,
                index,
                Some(windows::core::PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            );
            if res.is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        let _ = RegCloseKey(handle);
    }
    out
}

pub fn send_targets() -> Vec<super::SendTarget> {
    use super::{is_favourite, SendKind, SendTarget};
    let mut out: Vec<SendTarget> = Vec::new();

    for (class, files, folders) in [
        ("*", true, false),
        ("Directory", false, true),
        ("AllFilesystemObjects", true, true),
    ] {
        let shell = format!(r"{class}\shell");
        for verb in classes_subkeys(&shell) {
            let key = format!(r"{shell}\{verb}");
            let label = classes_value(&key, "")
                .or_else(|| classes_value(&key, "MUIVerb"))
                .unwrap_or_else(|| verb.clone())
                .replace('&', "");
            let wanted = label.to_lowercase().starts_with("send to") || is_favourite(&label);
            if !wanted {
                continue;
            }
            let Some(command) = classes_value(&format!(r"{key}\command"), "") else {
                continue;
            };
            match out.iter_mut().find(|t| t.label == label) {
                Some(t) => {
                    t.files |= files;
                    t.folders |= folders;
                }
                None => out.push(SendTarget {
                    label,
                    kind: SendKind::Command(command),
                    pinned: true,
                    files,
                    folders,
                }),
            }
        }
    }

    let send_to = dirs::config_dir().map(|d| d.join(r"Microsoft\Windows\SendTo"));
    let entries = send_to.and_then(|d| std::fs::read_dir(d).ok());
    for path in entries.into_iter().flatten().flatten().map(|e| e.path()) {
        let runnable = path.extension().is_some_and(|x| {
            ["lnk", "exe", "bat", "cmd"]
                .iter()
                .any(|k| x.eq_ignore_ascii_case(k))
        });
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        if !runnable {
            continue;
        }
        let pinned = is_favourite(&name);
        let label = if pinned {
            format!("Send to {}", name.trim_start_matches("Send to "))
        } else {
            name
        };
        if !out.iter().any(|t| t.label.eq_ignore_ascii_case(&label)) {
            out.push(SendTarget {
                label,
                kind: SendKind::Shortcut(path),
                pinned,
                files: true,
                folders: true,
            });
        }
    }
    out.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    out
}

pub fn send_to(target: &super::SendTarget, paths: &[PathBuf]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    match &target.kind {
        super::SendKind::Command(command) => {
            for path in paths {
                let (program, args) = super::command_for(command, &path.to_string_lossy())
                    .ok_or("This menu entry has a command that cannot be read")?;
                std::process::Command::new(program)
                    .raw_arg(args)
                    .spawn()
                    .map_err(|e| format!("{}: {e}", target.label))?;
            }
            Ok(())
        }
        super::SendKind::Shortcut(link) => {
            let args: Vec<String> = paths
                .iter()
                .map(|p| format!("\"{}\"", p.display()))
                .collect();
            let file = wide(link.as_os_str());
            let params = HSTRING::from(args.join(" "));
            let res = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR::null(),
                    PCWSTR(file.as_ptr()),
                    &params,
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if res.0 as usize > 32 {
                Ok(())
            } else {
                Err(format!("Windows could not start {}", target.label))
            }
        }
    }
}

/// Complete an older Win+E replacement with the keys added since.
pub fn upgrade_default_explorer() {
    if super::default_app::needs_upgrade(&UserSoftware) {
        let _ = set_default_explorer(true);
    }
}

/// Show a shell place in File Explorer. "opennewwindow" is Explorer's own verb
/// there, so it does not come back to us.
pub fn open_in_explorer(place: &str) {
    // A guard in case Windows routes it back anyway.
    let log = std::env::temp_dir().join("fuckwindowsexplorer-forward.txt");
    let recent = std::fs::metadata(&log)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 3));
    if recent && std::fs::read_to_string(&log).is_ok_and(|last| last == place) {
        return;
    }
    let _ = std::fs::write(&log, place);
    let file = HSTRING::from(place);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: windows::core::w!("opennewwindow"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = AllowSetForegroundWindow(u32::MAX);
        let _ = ShellExecuteExW(&mut info);
        if init.is_ok() {
            CoUninitialize();
        }
    }
}
