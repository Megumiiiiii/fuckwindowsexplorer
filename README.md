# fuckwindowsexplorer

A **100% pure-Rust** Windows Explorer replacement that merges **fuckwindowsexplorer** (sub-5ms multi-core file search) and **purge** (safe-by-default junk cleaner, duplicate finder, large file scanner & storage map) into a single ultra-lightweight native binary — **no WebView2, no Chromium, no Node.js**.

> [!IMPORTANT]
> **Disclaimer — Personal Project / Personal Use**
> This repository is a personal project provided **"as is"** under the MIT License without any warranty or SLA.

## Highlights

- **Windows 11 File Explorer layout**: tabs in the title bar with snap layouts, breadcrumb address bar, command bar, navigation pane, Home, Gallery, This PC, all eight view modes, grouping, details and preview panes, light and dark.
- **The real Windows pieces**: system icons and thumbnails, Segoe UI and Segoe Fluent Icons, `IFileOperation` for copy/move/delete (native progress and conflict dialogs), the shared file clipboard, and "Show more options" opening the classic shell menu.
- **Two separate switches** (Options):
  - *Replace File Explorer*: Win+E, folders, drives and "Show in folder" open here.
  - *Keep in the tray when closed*: X closes the window, a tray icon keeps the Alt+Space search alive. Autostart is a Setup checkbox (off by default); the app never registers it itself.
- **One process**: every window and the tray share a single file index; starting the program again just opens a window.
- **Instant search** from a multi-core disk index, and the Purge disk tools at the bottom of the navigation pane.
- Drag files out into browsers and chats, per-folder view settings, "Send to" apps in the context menu, extract to a folder named after the archive.

### Not the same as Explorer (yet)

- Network locations, Recycle Bin and Control Panel open in Windows' own Explorer.
- Programs that launch `explorer.exe /select` by name (instead of the Windows "Show in folder" call) still get Windows' Explorer.

### Install

Use `fuckwindowsexplorer-setup.exe` from the latest release (per-user, no admin). Turn on Win+E and Alt+Space from the installed app; uninstalling restores both.

### Undo the Win+E replacement

Untick it in Options, or run `fuckwindowsexplorer.exe --unset-default`.

## Build from Source

```powershell
cargo test
cargo build --release
```

Output binary: `target/release/fuckwindowsexplorer.exe`

## License

MIT — see [LICENSE](LICENSE).
