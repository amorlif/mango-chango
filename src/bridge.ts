import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Drive, HashResult, IsoInfo, LogEvent, ProgressEvent, WriteRequest } from "./types";

export function runningInTauri() {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const mockDrives: Drive[] = [
  {
    id: "mock-kingston",
    name: "Kingston DataTraveler",
    size: 32 * 1000 * 1000 * 1000,
    bus: "usb",
    removable: true,
    system: false,
    mounted: false,
  },
  {
    id: "mock-sandisk",
    name: "SanDisk Ultra",
    size: 64 * 1000 * 1000 * 1000,
    bus: "usb",
    removable: true,
    system: false,
    mounted: true,
  },
];

let mockIso: IsoInfo | null = null;
const progressHandlers = new Set<(e: ProgressEvent) => void>();
const logHandlers = new Set<(e: LogEvent) => void>();

function emitProgress(e: ProgressEvent) {
  progressHandlers.forEach((h) => h(e));
}
function emitLog(e: LogEvent) {
  logHandlers.forEach((h) => h(e));
}

async function inspectFile(file: File): Promise<IsoInfo> {
  const head = new Uint8Array(await file.slice(0, Math.min(file.size, 4 * 1024 * 1024)).arrayBuffer());
  const hybridMbr = file.size >= 512 && head[510] === 0x55 && head[511] === 0xaa;
  const pvd = head.subarray(32768, 32768 + 2048);
  const validIso = pvd.length >= 6 && String.fromCharCode(...pvd.subarray(1, 6)) === "CD001";
  let volumeId = "";
  if (validIso) {
    volumeId = new TextDecoder("ascii").decode(pvd.subarray(40, 72)).trim();
  }
  const scan = new TextDecoder("latin1").decode(head).toUpperCase();
  const looksLikeWindows = /SOURCES|INSTALL\.WIM|BOOTMGR|SETUP\.EXE/.test(scan);
  const looksLikeLinux = /ISOLINUX|CASPER|ARCHISO|SQUASHFS|GRUB/.test(scan);
  const hasEfi = scan.includes("EFI") || scan.includes("BOOTX64.EFI");
  mockIso = {
    path: file.name,
    name: file.name,
    size: file.size,
    validIso,
    hybridMbr,
    volumeId,
    kind: looksLikeWindows ? "windows" : looksLikeLinux ? "linux" : validIso ? "iso" : "unknown",
    hasEfi,
    looksLikeWindows,
    looksLikeLinux,
    recommendedMode: looksLikeWindows && !hybridMbr ? "iso" : "dd",
    notes: [
      "Это предпросмотр интерфейса в браузере. Писать на флешку умеет только окно TraifulKaiful (Tauri), от администратора.",
    ],
    maxFileSize: 0,
    fileCount: 0,
    needsNtfs: false,
  };
  return mockIso;
}

export async function pickIso(): Promise<string | null> {
  if (!runningInTauri()) return null;
  return invoke<string | null>("pick_iso");
}

export async function inspectIso(path: string, file?: File): Promise<IsoInfo> {
  if (runningInTauri()) {
    return invoke<IsoInfo>("inspect_iso", { path });
  }
  if (file) return inspectFile(file);
  throw new Error("Выбери ISO-файл.");
}

export async function listDrives(): Promise<Drive[]> {
  if (runningInTauri()) {
    return invoke<Drive[]>("list_drives");
  }
  return mockDrives;
}

export async function hashIso(path: string, file?: File): Promise<HashResult> {
  if (runningInTauri()) {
    return invoke<HashResult>("hash_iso", { path });
  }
  if (!file) throw new Error("Нет файла для проверки.");
  emitLog({ level: "info", message: "Считаю SHA-256 в браузере…" });
  const buf = await file.arrayBuffer();
  emitProgress({
    phase: "hash",
    current: file.size,
    total: file.size,
    message: "Проверка образа",
  });
  const digest = await crypto.subtle.digest("SHA-256", buf);
  const sha256 = [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
  emitLog({ level: "ok", message: `SHA-256 ${sha256}` });
  emitLog({ level: "info", message: "MD5 в браузере не считаю — он нужен в десктопе." });
  return { sha256, md5: "—", size: file.size };
}

export async function startWrite(req: WriteRequest): Promise<void> {
  if (runningInTauri()) {
    return invoke("start_write", { req });
  }
  emitLog({
    level: "warn",
    message: "Браузер не умеет стереть флешку. Это демонстрация шкалы. Запусти через npm run tauri dev.",
  });
  const total = 100;
  for (let i = 0; i <= total; i += 2) {
    await new Promise((r) => setTimeout(r, 40));
    emitProgress({
      phase: i < 100 ? "write" : "done",
      current: i,
      total,
      message: i < 100 ? "Запись" : "Готово",
    });
  }
  emitLog({ level: "ok", message: "Демо закончилось. Реальная запись — только в приложении." });
}

export async function cancelWork(): Promise<void> {
  if (runningInTauri()) {
    await invoke("cancel_work");
  }
}

export async function onProgress(handler: (e: ProgressEvent) => void): Promise<UnlistenFn> {
  progressHandlers.add(handler);
  let off: UnlistenFn = () => {};
  if (runningInTauri()) {
    off = await listen<ProgressEvent>("progress", (ev) => handler(ev.payload));
  }
  return () => {
    progressHandlers.delete(handler);
    off();
  };
}

export async function onLog(handler: (e: LogEvent) => void): Promise<UnlistenFn> {
  logHandlers.add(handler);
  let off: UnlistenFn = () => {};
  if (runningInTauri()) {
    off = await listen<LogEvent>("log", (ev) => handler(ev.payload));
  }
  return () => {
    logHandlers.delete(handler);
    off();
  };
}

export function formatBytes(n: number) {
  if (n >= 1_000_000_000) return `${(n / 1_000_000_000).toFixed(1)} ГБ`;
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(0)} МБ`;
  if (n >= 1000) return `${(n / 1000).toFixed(0)} КБ`;
  return `${n} Б`;
}
