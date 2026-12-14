# fuckwindowsexplorer

A blazing-fast local file & folder finder for Windows built with **Tauri v2 (Rust + React/Tailwind)** — because waiting on Windows Explorer's *"Working on it..."* takes forever.

> [!IMPORTANT]
> **Disclaimer — Personal Project / Personal Use**
> This repository is a **personal project built primarily for personal use**. It is provided **"as is"** under the MIT License without any warranty or SLA.

## Highlights

- **Sub-5ms Instant Search** — Multi-core Rust (`rayon`) indexes all your Windows drives into memory and caches the index locally so results appear as fast as you type.
- **1-Click Reveal in Windows Explorer** — Press `Enter` or click any result to immediately open and highlight the exact file or folder in Windows Explorer (`explorer /select,<path>`).
- **Keyboard-First Shortcuts**
  - Global hotkey to pop up anywhere: tries **`Win + F`** first; if Windows reserves `Win + F` for Feedback Hub, automatically falls back to **`Alt + Space`** (customizable in Settings).
  - `Enter` / Click → Reveal in Windows Explorer
  - `Ctrl + Enter` → Open file/folder directly
  - `Ctrl + C` → Copy full path
  - `Esc` → Hide to System Tray (keeps index hot in RAM for 0ms wakeup)
- **Smart Inline Filters** — Use `folder:`, `file:`, `ext:mp4`, or click category & drive pills (`C:`, `D:`, etc.).
- **Liquid Glass + GitHub Light/Dark UI** — Clean, lightweight (~10 MB installer), zero telemetry.

## Download

Grab the latest Windows installer (`*-setup.exe`) or portable `fuckwindowsexplorer.exe` from [Releases](https://github.com/Megumiiiiii/fuckwindowsexplorer/releases/latest).

## License

MIT — see [LICENSE](LICENSE).
