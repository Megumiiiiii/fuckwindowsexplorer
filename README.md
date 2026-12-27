# fuckwindowsexplorer

A **100% pure-Rust** Windows Explorer replacement that merges **fuckwindowsexplorer** (sub-5ms multi-core file search) and **purge** (safe-by-default junk cleaner, duplicate finder, large file scanner & storage map) into a single ultra-lightweight native binary — **no WebView2, no Chromium, no Node.js**.

> [!IMPORTANT]
> **Disclaimer — Personal Project / Personal Use**
> This repository is a personal project provided **"as is"** under the MIT License without any warranty or SLA.

## Highlights

- **Ultra-Low RAM (Pure Rust + `egui` / `glow`)**: Replaces the ~300 MB+ Tauri/WebView2 runtime with a native GPU-accelerated Rust UI and a memory-compact interned search index cached via `bincode`.
- **Full Multi-Tab Windows Explorer Replacement**:
  - Tabs (`Ctrl+T` / `Ctrl+W`), Back/Forward/Up (`Alt+Left/Right/Up`), Breadcrumb & editable address bar (`Ctrl+L`)
  - Fast sortable virtualized file table (Name, Size, Type, Modified), multi-select, inline folder filter
  - Full file operations: Copy/Cut/Paste (`Ctrl+C/X/V`), Rename (`F2`), New Folder (`Ctrl+Shift+N`), Safe Recycle Bin (`Delete`), Guarded Permanent Delete (`Shift+Delete`), Open Terminal Here, Reveal in Windows Explorer
  - Live text/code preview inspector pane & live process RAM readout in the status bar
- **Sub-5ms Instant Global Search (`Ctrl+F`)**:
  - Parallel multi-core (`rayon`) full-disk indexer with smart inline filters (`folder:`, `file:`, `ext:mp4`), category pills, and drive pills
- **Built-in Purge Suite**:
  - **Clean Up (Junk)**: App caches, browser caches, GPU shader caches, package manager caches, local AI/ML caches, stale dev project folders (`node_modules`, `target`, `.venv`, `.next`), old Downloads installers, and secondary-drive temp files
  - **Duplicate Finder**: 3-stage parallel exact duplicate detector (file size → partial SHA-256 → full SHA-256) with `Select All Extra Copies (Keep Oldest)`
  - **Large Files**: Fast parallel large-file finder with configurable minimum MB
  - **Storage Map**: Proportional horizontal drill-down bars for any drive or folder
  - **Recently Removed**: Safe Recycle Bin history with 1-click restore
  - **Never-Touch Guardrails**: Critical OS and user root folders are hard-protected from deletion

## Build from Source

```powershell
cargo test
cargo build --release
```

Output binary: `target/release/fuckwindowsexplorer.exe`

## License

MIT — see [LICENSE](LICENSE).
