# fuckwindowsexplorer

A **100% pure-Rust** Windows Explorer replacement that merges **fuckwindowsexplorer** (sub-5ms multi-core file search) and **purge** (safe-by-default junk cleaner, duplicate finder, large file scanner & storage map) into a single ultra-lightweight native binary — **no WebView2, no Chromium, no Node.js**.

> [!IMPORTANT]
> **Disclaimer — Personal Project / Personal Use**
> This repository is a personal project provided **"as is"** under the MIT License without any warranty or SLA.

## Highlights

- **Windows 11 File Explorer layout**: tabs in the title bar with snap layouts, breadcrumb address bar, command bar, navigation pane, Home, Gallery, This PC, all eight view modes, grouping, details and preview panes, light and dark.
- **The real Windows pieces**: system icons and thumbnails, Segoe UI and Segoe Fluent Icons, `IFileOperation` for copy/move/delete (native progress and conflict dialogs), the shared file clipboard, and "Show more options" opening the classic shell menu.
- **Two separate switches** (Options):
  - *Replace File Explorer*: Win+E, folders and drives open here.
  - *Alt+Space search*: a floating Spotlight-style search that starts with Windows.
- **Instant search** from a multi-core disk index, and the Purge disk tools under `…` > Disk tools.

### Not the same as Explorer (yet)

- Files cannot be dragged out into other programs.
- Network locations, Recycle Bin and Control Panel open in Windows' own Explorer.
- "Show in folder" from browsers and other apps still opens Windows' Explorer.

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
