import { invoke } from "@tauri-apps/api/core";

export interface SearchHit {
  name: string;
  path: string;
  parentDir: string;
  drive: string;
  extension: string;
  isDir: boolean;
  sizeBytes: number;
  modifiedMs: number;
  score: number;
}

export interface SearchResponse {
  hits: SearchHit[];
  totalMatches: number;
  indexedCount: number;
  elapsedMs: number;
}

export interface IndexStatus {
  indexedCount: number;
  drives: string[];
  indexing: boolean;
  lastIndexedAt: string | null;
  activeHotkey: string;
  hotkeyNote: string | null;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const MOCK_ENTRIES: SearchHit[] = [
  {
    name: "purge",
    path: "C:\\Users\\megum\\OneDrive\\Documents\\agy-prpject\\purge",
    parentDir: "C:\\Users\\megum\\OneDrive\\Documents\\agy-prpject",
    drive: "C:",
    extension: "",
    isDir: true,
    sizeBytes: 0,
    modifiedMs: Date.now() - 3600_000,
    score: 100,
  },
  {
    name: "Purge_0.1.1_x64-setup.exe",
    path: "C:\\Users\\megum\\Downloads\\Purge_0.1.1_x64-setup.exe",
    parentDir: "C:\\Users\\megum\\Downloads",
    drive: "C:",
    extension: "exe",
    isDir: false,
    sizeBytes: 4_820_000,
    modifiedMs: Date.now() - 1800_000,
    score: 90,
  },
  {
    name: "demo-capture-4k.mp4",
    path: "D:\\Videos\\demo-capture-4k.mp4",
    parentDir: "D:\\Videos",
    drive: "D:",
    extension: "mp4",
    isDir: false,
    sizeBytes: 3_840_000_000,
    modifiedMs: Date.now() - 86_400_000 * 4,
    score: 80,
  },
  {
    name: "Projects",
    path: "D:\\Projects",
    parentDir: "D:\\",
    drive: "D:",
    extension: "",
    isDir: true,
    sizeBytes: 0,
    modifiedMs: Date.now() - 86_400_000 * 2,
    score: 75,
  },
  {
    name: "invoice-2026-dec.pdf",
    path: "C:\\Users\\megum\\Documents\\invoice-2026-dec.pdf",
    parentDir: "C:\\Users\\megum\\Documents",
    drive: "C:",
    extension: "pdf",
    isDir: false,
    sizeBytes: 245_000,
    modifiedMs: Date.now() - 86_400_000 * 1,
    score: 70,
  },
];

let mockHotkey = "Alt+Space";

export async function searchFiles(
  query: string,
  category: string,
  drive: string,
  limit = 80,
): Promise<SearchResponse> {
  if (!isTauriRuntime()) {
    const q = query.trim().toLowerCase();
    const hits = MOCK_ENTRIES.filter((e) => {
      if (drive !== "ALL" && e.drive !== drive) return false;
      if (category === "folders" && !e.isDir) return false;
      if (category === "files" && e.isDir) return false;
      if (!q) return true;
      return e.name.toLowerCase().includes(q) || e.path.toLowerCase().includes(q);
    }).slice(0, limit);
    return {
      hits,
      totalMatches: hits.length,
      indexedCount: 148_420,
      elapsedMs: 1.24,
    };
  }
  return invoke<SearchResponse>("search_files", { query, category, drive, limit });
}

export async function getIndexStatus(): Promise<IndexStatus> {
  if (!isTauriRuntime()) {
    return {
      indexedCount: 148_420,
      drives: ["C:\\", "D:\\"],
      indexing: false,
      lastIndexedAt: new Date().toISOString(),
      activeHotkey: mockHotkey,
      hotkeyNote:
        "Windows reserves Win+F for Feedback Hub, so Alt+Space is active by default (customizable in Settings).",
    };
  }
  return invoke<IndexStatus>("get_index_status");
}

export async function rebuildIndex(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("rebuild_index");
}

export async function setHotkey(shortcut: string): Promise<string> {
  if (!isTauriRuntime()) {
    mockHotkey = shortcut;
    return shortcut;
  }
  return invoke<string>("set_hotkey", { shortcut });
}

export async function revealInExplorer(path: string): Promise<void> {
  if (!isTauriRuntime()) {
    console.info("[Preview] explorer /select,", path);
    return;
  }
  return invoke<void>("reveal_in_explorer", { path });
}

export async function openPath(path: string): Promise<void> {
  if (!isTauriRuntime()) {
    console.info("[Preview] open", path);
    return;
  }
  return invoke<void>("open_path", { path });
}

export async function hideWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("hide_window");
}
