import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  Search,
  Folder,
  File,
  FolderOpen,
  ExternalLink,
  Copy,
  RefreshCw,
  Sun,
  Moon,
  Settings,
  X,
  Check,
  Zap,
  HardDrive,
} from "lucide-react";
import * as api from "./lib/api";
import type { IndexStatus, SearchHit } from "./lib/api";

const CATEGORIES = [
  { id: "all", label: "All" },
  { id: "folders", label: "Folders" },
  { id: "files", label: "Files" },
  { id: "video", label: "Videos" },
  { id: "image", label: "Images" },
  { id: "docs", label: "Docs" },
  { id: "code", label: "Code" },
  { id: "archive", label: "Archives" },
] as const;

const HOTKEY_PRESETS = [
  { value: "Super+F", label: "Win + F (may conflict with Feedback Hub)" },
  { value: "Alt+Space", label: "Alt + Space (Recommended)" },
  { value: "Control+Shift+F", label: "Ctrl + Shift + F" },
  { value: "Control+Alt+F", label: "Ctrl + Alt + F" },
];

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1000)), units.length - 1);
  const val = bytes / Math.pow(1000, i);
  return `${i <= 1 ? Math.round(val) : val.toFixed(1)} ${units[i]}`;
}

export default function App() {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("all");
  const [drive, setDrive] = useState("ALL");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [totalMatches, setTotalMatches] = useState(0);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [status, setStatus] = useState<IndexStatus | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [dark, setDark] = useState(() =>
    typeof window !== "undefined"
      ? (localStorage.getItem("color-scheme") ??
          (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light")) ===
        "dark"
      : true,
  );

  const inputRef = useRef<HTMLInputElement | null>(null);
  const rowRefs = useRef<Array<HTMLDivElement | null>>([]);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((c) => (c === msg ? null : c));
    }, 2600);
  }, []);

  const toggleTheme = () => {
    const next = !dark;
    setDark(next);
    const val = next ? "dark" : "light";
    const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
    if (meta) meta.content = val;
    try {
      localStorage.setItem("color-scheme", val);
    } catch {
      // ignore
    }
  };

  const refreshStatus = useCallback(async () => {
    const st = await api.getIndexStatus();
    setStatus(st);
  }, []);

  const runSearch = useCallback(
    async (q: string, cat: string, drv: string) => {
      const res = await api.searchFiles(q, cat, drv, 80);
      setHits(res.hits);
      setTotalMatches(res.totalMatches);
      setElapsedMs(res.elapsedMs);
      setSelectedIndex(0);
    },
    [],
  );

  useEffect(() => {
    refreshStatus();
    runSearch("", "all", "ALL");
    inputRef.current?.focus();

    if (!api.isTauriRuntime()) return;

    const unlistenFocus = listen("focus-search", () => {
      inputRef.current?.focus();
      inputRef.current?.select();
    });
    const unlistenIndex = listen("index-updated", () => {
      refreshStatus();
      runSearch(query, category, drive);
    });

    return () => {
      unlistenFocus.then((fn) => fn());
      unlistenIndex.then((fn) => fn());
    };
  }, [refreshStatus, runSearch]); // eslint-disable-line react-hooks/exhaustive-deps

  // Re-run instant search on query/filter change
  useEffect(() => {
    runSearch(query, category, drive);
  }, [query, category, drive, runSearch]);

  // Poll index status while indexing
  useEffect(() => {
    if (!status?.indexing) return;
    const id = window.setInterval(refreshStatus, 1200);
    return () => window.clearInterval(id);
  }, [status?.indexing, refreshStatus]);

  useEffect(() => {
    rowRefs.current[selectedIndex]?.scrollIntoView({ block: "nearest" });
  }, [selectedIndex]);

  const handleReveal = async (item: SearchHit) => {
    await api.revealInExplorer(item.path);
    showToast(`Opened in Explorer: ${item.name}`);
  };

  const handleOpen = async (item: SearchHit) => {
    await api.openPath(item.path);
  };

  const handleCopyPath = async (item: SearchHit) => {
    try {
      await navigator.clipboard.writeText(item.path);
      showToast(`Copied: ${item.path}`);
    } catch {
      showToast("Clipboard unavailable");
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelectedIndex((i) => Math.min(hits.length - 1, i + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedIndex((i) => Math.max(0, i - 1));
    } else if (e.key === "Enter" && hits[selectedIndex]) {
      e.preventDefault();
      if (e.ctrlKey || e.metaKey) {
        handleOpen(hits[selectedIndex]);
      } else {
        handleReveal(hits[selectedIndex]);
      }
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c" && hits[selectedIndex]) {
      if (window.getSelection()?.toString()) return;
      e.preventDefault();
      handleCopyPath(hits[selectedIndex]);
    } else if (e.key === "Escape") {
      if (showSettings) {
        setShowSettings(false);
      } else if (query) {
        setQuery("");
      } else {
        api.hideWindow();
      }
    }
  };

  const handleChangeHotkey = async (shortcut: string) => {
    try {
      await api.setHotkey(shortcut);
      await refreshStatus();
      showToast(`Global hotkey set to ${shortcut}`);
    } catch (err) {
      showToast(String(err));
    }
  };

  const handleReindex = async () => {
    await api.rebuildIndex();
    await refreshStatus();
    showToast("Rebuilding file index across all drives…");
  };

  const driveChoices = [
    "ALL",
    ...(status?.drives ?? []).map((d) => d.replace(/\\+$/, "").toUpperCase()),
  ];

  return (
    <div
      onKeyDown={handleKeyDown}
      className="fwe-shell flex h-screen w-screen flex-col overflow-hidden p-4 text-fg-default"
    >
      {/* Top Spotlight Search Card */}
      <div className="glass-panel flex flex-col rounded-2xl border border-border-default bg-canvas-subtle overflow-hidden flex-1 min-h-0">
        {/* Search Input Row */}
        <div className="flex items-center gap-3 border-b border-border-muted px-4 py-3.5">
          {/* Custom SVG Logo */}
          <svg
            width="28"
            height="28"
            viewBox="0 0 36 36"
            fill="none"
            className="shrink-0"
            aria-hidden="true"
          >
            <rect width="36" height="36" rx="10" fill="url(#fwe-g)" />
            <defs>
              <linearGradient id="fwe-g" x1="2" y1="2" x2="34" y2="34" gradientUnits="userSpaceOnUse">
                <stop stopColor="#f59e0b" />
                <stop offset="1" stopColor="#ea580c" />
              </linearGradient>
            </defs>
            <circle cx="16.5" cy="16.5" r="7" stroke="white" strokeWidth="2.6" />
            <path d="M22 22L27.5 27.5" stroke="white" strokeWidth="2.8" strokeLinecap="round" />
            <path d="M17.2 12.2L14 17H17L15.8 20.8L19.4 15.8H16.4L17.2 12.2Z" fill="white" />
          </svg>

          <Search className="h-4 w-4 text-fg-subtle shrink-0" />

          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search files & folders instantly… (try: folder: or ext:mp4)"
            className="flex-1 bg-transparent text-base font-medium text-fg-default placeholder:text-fg-subtle focus:outline-none min-w-0"
            autoFocus
          />

          {query && (
            <button
              type="button"
              onClick={() => {
                setQuery("");
                inputRef.current?.focus();
              }}
              className="rounded-md p-1 text-fg-muted hover:bg-canvas-elevated hover:text-fg-default"
              title="Clear search"
            >
              <X className="h-4 w-4" />
            </button>
          )}

          {status && (
            <button
              type="button"
              onClick={() => setShowSettings((s) => !s)}
              title="Global Hotkey & Settings"
              className="hidden sm:inline-flex items-center gap-1 rounded-md border border-border-muted bg-canvas-inset px-2 py-1 font-mono text-[10px] font-semibold text-fg-muted hover:border-accent-fg/60 hover:text-fg-default transition-colors shrink-0"
            >
              <Zap className="h-3 w-3 text-accent-fg" />
              {status.activeHotkey.replace("Super", "Win").replace("Control", "Ctrl")}
            </button>
          )}

          <button
            type="button"
            onClick={handleReindex}
            disabled={status?.indexing}
            title="Rebuild file index"
            className="rounded-lg p-1.5 text-fg-muted hover:bg-canvas-elevated hover:text-fg-default transition-colors disabled:opacity-50"
          >
            <RefreshCw className={`h-4 w-4 ${status?.indexing ? "animate-spin text-accent-fg" : ""}`} />
          </button>

          <button
            type="button"
            onClick={toggleTheme}
            title="Toggle Light / Dark theme"
            className="rounded-lg p-1.5 text-fg-muted hover:bg-canvas-elevated hover:text-fg-default transition-colors"
          >
            {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
          </button>

          <button
            type="button"
            onClick={() => setShowSettings((s) => !s)}
            title="Settings"
            className={`rounded-lg p-1.5 transition-colors ${
              showSettings
                ? "bg-accent-subtle text-accent-fg"
                : "text-fg-muted hover:bg-canvas-elevated hover:text-fg-default"
            }`}
          >
            <Settings className="h-4 w-4" />
          </button>
        </div>

        {/* Inline Settings Panel */}
        {showSettings && (
          <div className="border-b border-border-muted bg-canvas-inset/80 px-4 py-3 space-y-2.5 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-semibold text-fg-default">Global Hotkey</span>
              <div className="flex flex-wrap gap-1.5">
                {HOTKEY_PRESETS.map((p) => {
                  const active = status?.activeHotkey === p.value;
                  return (
                    <button
                      key={p.value}
                      type="button"
                      onClick={() => handleChangeHotkey(p.value)}
                      className={`inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                        active
                          ? "border-accent-fg bg-accent-subtle text-accent-fg"
                          : "border-border-default bg-canvas-elevated text-fg-muted hover:text-fg-default"
                      }`}
                    >
                      {active && <Check className="h-3 w-3" />}
                      {p.value.replace("Super", "Win").replace("Control", "Ctrl")}
                    </button>
                  );
                })}
              </div>
            </div>
            {status?.hotkeyNote && (
              <p className="text-[11px] text-fg-muted">{status.hotkeyNote}</p>
            )}
          </div>
        )}

        {/* Filter Chips & Drive Pills */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border-muted px-4 py-2 bg-canvas-inset/40">
          <div className="flex flex-wrap items-center gap-1">
            {CATEGORIES.map((c) => (
              <button
                key={c.id}
                type="button"
                onClick={() => setCategory(c.id)}
                className={`rounded-md px-2.5 py-1 text-[11px] font-semibold transition-colors ${
                  category === c.id
                    ? "bg-accent-subtle text-accent-fg border border-accent-fg/30"
                    : "text-fg-muted hover:bg-canvas-elevated hover:text-fg-default border border-transparent"
                }`}
              >
                {c.label}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-1">
            {driveChoices.map((d) => (
              <button
                key={d}
                type="button"
                onClick={() => setDrive(d)}
                className={`inline-flex items-center gap-1 rounded-md px-2 py-1 font-mono text-[10px] font-semibold transition-colors ${
                  drive === d
                    ? "bg-canvas-elevated text-fg-default border border-border-default"
                    : "text-fg-subtle hover:text-fg-default border border-transparent"
                }`}
              >
                {d !== "ALL" && <HardDrive className="h-3 w-3" />}
                {d === "ALL" ? "All Drives" : d}
              </button>
            ))}
          </div>
        </div>

        {/* Results List */}
        <div className="flex-1 overflow-y-auto divide-y divide-border-muted/60">
          {hits.length === 0 ? (
            <div className="flex h-full flex-col items-center justify-center py-12 text-center px-6">
              <Search className="h-8 w-8 text-fg-subtle mb-2" />
              <div className="text-sm font-semibold text-fg-default">
                {status?.indexing ? "Indexing your drives…" : "No matching files or folders"}
              </div>
              <p className="text-xs text-fg-muted mt-1">
                Try shorter keywords or switch drives / category filters above.
              </p>
            </div>
          ) : (
            hits.map((item, idx) => {
              const selected = idx === selectedIndex;
              return (
                <div
                  key={item.path}
                  ref={(el) => {
                    rowRefs.current[idx] = el;
                  }}
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => handleReveal(item)}
                  className={`group flex cursor-pointer items-center gap-3 px-4 py-2.5 transition-colors ${
                    selected ? "bg-accent-subtle/60" : "hover:bg-canvas-elevated/50"
                  }`}
                >
                  <div
                    className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border border-border-muted ${
                      item.isDir
                        ? "bg-accent-subtle text-accent-fg"
                        : "bg-canvas-inset text-fg-muted"
                    }`}
                  >
                    {item.isDir ? (
                      <Folder className="h-4 w-4" />
                    ) : (
                      <File className="h-4 w-4" />
                    )}
                  </div>

                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-semibold text-fg-default truncate">
                        {item.name}
                      </span>
                      {!item.isDir && item.extension && (
                        <span className="rounded bg-canvas-inset border border-border-muted px-1.5 py-0.5 font-mono text-[9px] font-semibold uppercase leading-none text-fg-muted shrink-0">
                          {item.extension}
                        </span>
                      )}
                    </div>
                    <div className="text-[11px] font-mono text-fg-subtle truncate mt-0.5">
                      {item.parentDir}
                    </div>
                  </div>

                  {!item.isDir && item.sizeBytes > 0 && (
                    <span className="hidden sm:inline text-xs font-medium text-fg-muted tabular-nums shrink-0">
                      {formatBytes(item.sizeBytes)}
                    </span>
                  )}

                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleReveal(item);
                      }}
                      title="Reveal in Windows Explorer (Enter)"
                      className="rounded-md p-1.5 text-fg-muted hover:bg-canvas-elevated hover:text-accent-fg transition-colors"
                    >
                      <FolderOpen className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleOpen(item);
                      }}
                      title="Open file/folder directly (Ctrl+Enter)"
                      className="rounded-md p-1.5 text-fg-muted hover:bg-canvas-elevated hover:text-fg-default transition-colors"
                    >
                      <ExternalLink className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleCopyPath(item);
                      }}
                      title="Copy full path (Ctrl+C)"
                      className="rounded-md p-1.5 text-fg-muted hover:bg-canvas-elevated hover:text-fg-default transition-colors"
                    >
                      <Copy className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>

        {/* Telemetry & Shortcuts Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border-muted bg-canvas-inset/60 px-4 py-2 text-[11px] text-fg-muted tabular-nums">
          <div className="flex items-center gap-2">
            <span className="font-semibold text-accent-fg">{elapsedMs.toFixed(2)} ms</span>
            <span>·</span>
            <span>{totalMatches.toLocaleString()} matches</span>
            <span>·</span>
            <span>
              {(status?.indexedCount ?? 0).toLocaleString()} indexed
              {status?.indexing ? " (updating…)" : ""}
            </span>
          </div>

          <div className="hidden sm:flex items-center gap-3 text-[10px] text-fg-subtle">
            <span><kbd className="font-mono font-semibold text-fg-muted">Enter</kbd> Explorer</span>
            <span><kbd className="font-mono font-semibold text-fg-muted">Ctrl+Enter</kbd> Open</span>
            <span><kbd className="font-mono font-semibold text-fg-muted">Ctrl+C</kbd> Copy Path</span>
            <span><kbd className="font-mono font-semibold text-fg-muted">Esc</kbd> Hide</span>
          </div>
        </div>
      </div>

      {toast && (
        <div
          role="status"
          className="glass-panel fixed bottom-7 right-7 z-50 rounded-xl border border-border-default bg-canvas-elevated px-3.5 py-2 text-xs font-medium text-fg-default shadow-xl"
        >
          {toast}
        </div>
      )}
    </div>
  );
}
