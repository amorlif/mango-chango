import { type DragEvent, type FormEvent, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  cancelWork,
  formatBytes,
  hashIso,
  inspectIso,
  listDrives,
  onLog,
  onProgress,
  pickIso,
  runningInTauri,
  startWrite,
} from "./bridge";
import type { Drive, HashResult, IsoInfo, LogEvent } from "./types";
import { DrivePicker } from "./DrivePicker";
import { GlowScroll } from "./GlowScroll";
import { Titlebar } from "./titlebar";
import "./App.css";

type Mode = "auto" | "dd" | "iso";

function Spark({ seed }: { seed: number }) {
  const d = useMemo(() => {
    const pts = Array.from({ length: 8 }, (_, i) => {
      const x = (i / 7) * 100;
      const y = 14 - ((Math.sin(seed + i * 1.1) + 1) / 2) * 12;
      return `${x},${y}`;
    });
    return `M ${pts.join(" L ")}`;
  }, [seed]);
  return (
    <svg className="spark" viewBox="0 0 100 18" preserveAspectRatio="none" aria-hidden>
      <path d={d} fill="none" stroke="rgba(255,255,255,0.7)" strokeWidth="1.6" strokeLinecap="round" />
    </svg>
  );
}

export default function App() {
  const [iso, setIso] = useState<IsoInfo | null>(null);
  const [file, setFile] = useState<File | undefined>();
  const [drives, setDrives] = useState<Drive[]>([]);
  const [driveId, setDriveId] = useState("");
  const [mode, setMode] = useState<Mode>("auto");
  const [partition, setPartition] = useState<"gpt" | "mbr">("gpt");
  const [target, setTarget] = useState<"uefi" | "bios">("uefi");
  const [fileSystem, setFileSystem] = useState<"auto" | "fat32" | "ntfs">("auto");
  const [label, setLabel] = useState("");
  const [verify, setVerify] = useState(true);
  const [hash, setHash] = useState<HashResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [phase, setPhase] = useState("idle");
  const [progress, setProgress] = useState(0);
  const [status, setStatus] = useState("Жду образ");
  const [logs, setLogs] = useState<LogEvent[]>([]);
  const [hot, setHot] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [typed, setTyped] = useState("");
  const [driveError, setDriveError] = useState("");
  const logRef = useRef<HTMLDivElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const desktop = runningInTauri();

  const drive = drives.find((d) => d.id === driveId);

  useEffect(() => {
    document.documentElement.classList.toggle("is-tauri", desktop);
    document.body.classList.toggle("is-tauri", desktop);
  }, [desktop]);

  useEffect(() => {
    let stop = false;
    const offs: Array<() => void> = [];
    (async () => {
      offs.push(
        await onProgress((e) => {
          if (stop) return;
          const p = e.total ? e.current / e.total : 0;
          setProgress(p);
          setPhase(e.phase);
          setStatus(e.message);
        }),
      );
      offs.push(
        await onLog((e) => {
          if (stop) return;
          setLogs((cur) => [...cur.slice(-180), e]);
        }),
      );
      try {
        const list = await listDrives();
        if (!stop) {
          setDrives(list);
          if (list[0]) setDriveId(list[0].id);
        }
      } catch (err) {
        if (!stop) setDriveError(String(err));
      }
    })();
    return () => {
      stop = true;
      offs.forEach((o) => o());
    };
  }, []);

  useEffect(() => {
    logRef.current?.scrollTo({ top: logRef.current.scrollHeight, behavior: "smooth" });
  }, [logs]);

  useEffect(() => {
    if (!iso) return;
    setMode("auto");
    setLabel(iso.volumeId || iso.name.replace(/\.iso$/i, "").slice(0, 11));
    setFileSystem(iso.needsNtfs ? "ntfs" : "auto");
    if (iso.hasEfi || iso.looksLikeWindows) {
      setPartition("gpt");
      setTarget("uefi");
    }
    setHash(null);
  }, [iso]);

  const fill = useMemo(() => {
    if (phase === "done") return 100;
    return Math.max(iso ? 10 : 0, Math.round(progress * 100));
  }, [phase, progress, iso]);

  const ringPct = useMemo(() => {
    if (phase === "done" || busy) return Math.max(fill, 4);
    if (iso && drive) return 28;
    if (iso || drive) return 16;
    return 8;
  }, [phase, busy, fill, iso, drive]);

  const ringOffset = useMemo(() => {
    const c = 2 * Math.PI * 70;
    const p = Math.min(1, Math.max(0, ringPct / 100));
    return c * (1 - p);
  }, [ringPct]);

  function log(level: string, message: string) {
    setLogs((cur) => [...cur.slice(-180), { level, message }]);
  }

  async function loadPath(path: string, f?: File) {
    try {
      const info = await inspectIso(path, f);
      setIso(info);
      setFile(f);
      log("ok", `Образ: ${info.name} · ${formatBytes(info.size)}`);
      info.notes.forEach((n) => log("info", n));
      setStatus("Образ выбран");
    } catch (err) {
      log("err", String(err));
    }
  }

  async function onPick() {
    if (!desktop) {
      fileRef.current?.click();
      return;
    }
    const path = await pickIso();
    if (path) await loadPath(path);
  }

  function onDrop(e: DragEvent) {
    e.preventDefault();
    setHot(false);
    if (desktop) {
      log("info", "В приложении ISO лучше выбрать кнопкой — так я вижу полный путь на диске.");
      void onPick();
      return;
    }
    const f = e.dataTransfer.files[0];
    if (f) void loadPath(f.name, f);
  }

  async function refreshDrives() {
    setDriveError("");
    try {
      const list = await listDrives();
      setDrives(list);
      if (!list.some((d) => d.id === driveId)) setDriveId(list[0]?.id ?? "");
      log("info", list.length ? `Флешек: ${list.length}` : "USB не видно. Воткни и обнови.");
    } catch (err) {
      setDriveError(String(err));
    }
  }

  async function onHash() {
    if (!iso) return;
    setBusy(true);
    setPhase("hash");
    setStatus("Проверка образа");
    try {
      const res = await hashIso(iso.path, file);
      setHash(res);
      setPhase("idle");
      setStatus("Образ проверен");
      setProgress(1);
    } catch (err) {
      log("err", String(err));
      setPhase("idle");
    } finally {
      setBusy(false);
    }
  }

  function askWrite() {
    if (!iso || !drive) return;
    setTyped("");
    setConfirm(true);
  }

  async function reallyWrite(e: FormEvent) {
    e.preventDefault();
    if (typed.trim().toUpperCase() !== "СТЕРЕТЬ" || !iso || !drive) return;
    setConfirm(false);
    setBusy(true);
    setProgress(0);
    setPhase("write");
    try {
      await startWrite({
        isoPath: iso.path,
        driveId: drive.id,
        mode,
        partition,
        target,
        fileSystem,
        label,
        verify,
      });
      setStatus("Готово");
      setPhase("done");
      setProgress(1);
    } catch (err) {
      log("err", String(err));
      setStatus("Ошибка");
      setPhase("idle");
    } finally {
      setBusy(false);
    }
  }

  async function onCancel() {
    await cancelWork();
    log("warn", "Стоп…");
  }

  const canWrite = Boolean(iso && drive && !busy);
  const pct = Math.round(progress * 100);
  const modeLabel = mode === "auto" ? "Авто" : mode === "dd" ? "DD" : "ISO";
  const kindLabel = iso?.looksLikeWindows ? "Windows" : iso?.looksLikeLinux ? "Linux" : iso ? "ISO" : "—";
  const pulseClass = busy ? "busy" : drive ? "" : "warn";
  const pulseText = busy ? "пишу…" : drive ? "USB на связи" : "жди флешку";
  const stickFill = busy || phase === "done" ? fill : iso ? 14 : 6;

  return (
    <div className="shell">
      <Titlebar />
      <GlowScroll>
        <header className="topbar">
          <motion.div
            className="brand-row"
            initial={{ opacity: 0, y: -10 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ type: "spring", stiffness: 260, damping: 22 }}
          >
            <motion.div
              className="mango-mark"
              aria-hidden
              animate={{ scale: [1, 1.05, 1] }}
              transition={{ duration: 3.6, repeat: Infinity, ease: "easeInOut" }}
            />
            <div>
              <h1>Манго Чанго</h1>
              <p className="crumb">загрузочная флешка · системный диск не трогаю</p>
            </div>
          </motion.div>
          <div className="top-right">
            <motion.div
              className={`side-pulse ${pulseClass}`}
              key={pulseText}
              initial={{ opacity: 0, scale: 0.96 }}
              animate={{ opacity: 1, scale: 1 }}
            >
              <i />
              {pulseText}
            </motion.div>
            <motion.div
              className="pill-status"
              key={status}
              initial={{ opacity: 0.4, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
            >
              {desktop ? "окно приложения" : "предпросмотр"} · {status}
            </motion.div>
          </div>
        </header>

        <div className="kpis">
          {[
            { cls: "k1", b: "Образ", strong: iso ? formatBytes(iso.size) : "0", em: iso ? iso.name : "ещё не выбран", seed: 1 },
            { cls: "k2", b: "Флешка", strong: drive ? formatBytes(drive.size) : "—", em: drive ? drive.name : "нет USB", seed: 2 },
            { cls: "k3", b: "Режим", strong: modeLabel, em: `${kindLabel} · ${partition.toUpperCase()} · ${target.toUpperCase()}`, seed: 3 },
            { cls: "k4", b: "Прогресс", strong: `${pct}%`, em: phase === "done" ? "готово" : busy ? "работаю" : "ожидание", seed: 4 },
          ].map((k, i) => (
            <motion.div
              key={k.b}
              className={`kpi ${k.cls}`}
              initial={{ opacity: 0, y: 16, scale: 0.98 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              transition={{ delay: 0.07 * i, type: "spring", stiffness: 260, damping: 20 }}
              whileHover={{ y: -4, scale: 1.01 }}
              layout
            >
              <b>{k.b}</b>
              <motion.strong key={k.strong} initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }}>
                {k.strong}
              </motion.strong>
              <em>{k.em}</em>
              <Spark seed={k.seed} />
            </motion.div>
          ))}
        </div>

        <div className="workspace">
          <motion.section
            className="card"
            initial={{ opacity: 0, y: 14 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ delay: 0.12, type: "spring", stiffness: 240, damping: 22 }}
          >
            <h3>Образ и параметры</h3>
            <motion.div
              className={`drop ${hot ? "hot" : ""}`}
              onClick={() => void onPick()}
              onDragOver={(e) => {
                e.preventDefault();
                setHot(true);
              }}
              onDragLeave={() => setHot(false)}
              onDrop={onDrop}
              whileHover={{ y: -2 }}
              whileTap={{ scale: 0.995 }}
            >
              <div>
                <h2>{iso ? iso.name : "Брось ISO сюда"}</h2>
                <p>
                  {iso
                    ? `${formatBytes(iso.size)}${iso.volumeId ? ` · ${iso.volumeId}` : ""}`
                    : "Windows или Linux. Можно выбрать файлом."}
                </p>
              </div>
              <div className="chips">
                {iso?.validIso ? <span className="chip on">ISO9660</span> : <span className="chip">ISO</span>}
                {iso?.hybridMbr ? <span className="chip on">гибрид</span> : null}
                {iso?.looksLikeWindows ? <span className="chip on">Windows</span> : null}
                {iso?.looksLikeLinux ? <span className="chip on">Linux</span> : null}
                {iso?.hasEfi ? <span className="chip on">UEFI</span> : null}
                {iso?.needsNtfs ? <span className="chip on">NTFS</span> : null}
              </div>
            </motion.div>
            <input
              ref={fileRef}
              type="file"
              accept=".iso,.img,.bin,application/x-iso9660-image"
              hidden
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void loadPath(f.name, f);
                e.target.value = "";
              }}
            />
            <AnimatePresence>
              {iso?.notes[0] ? (
                <motion.div className="banner" initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} exit={{ opacity: 0 }}>
                  {iso.notes[0]}
                </motion.div>
              ) : null}
            </AnimatePresence>
            {driveError ? <p className="banner">{driveError}</p> : null}

            <div className="grid">
              <DrivePicker drives={drives} driveId={driveId} disabled={busy} onChange={setDriveId} />
              <label className="field">
                Метка тома
                <input type="text" maxLength={11} value={label} onChange={(e) => setLabel(e.target.value)} disabled={busy} />
              </label>
            </div>

            <div className="opts">
              <div className="field">
                Схема
                <div className="seg">
                  <button type="button" aria-pressed={partition === "gpt"} onClick={() => setPartition("gpt")}>GPT</button>
                  <button type="button" aria-pressed={partition === "mbr"} onClick={() => setPartition("mbr")}>MBR</button>
                </div>
              </div>
              <div className="field">
                Цель
                <div className="seg">
                  <button type="button" aria-pressed={target === "uefi"} onClick={() => setTarget("uefi")}>UEFI</button>
                  <button type="button" aria-pressed={target === "bios"} onClick={() => setTarget("bios")}>BIOS</button>
                </div>
              </div>
              <div className="field">
                Режим
                <div className="seg">
                  <button type="button" aria-pressed={mode === "auto"} onClick={() => setMode("auto")}>Авто</button>
                  <button type="button" aria-pressed={mode === "dd"} onClick={() => setMode("dd")}>DD</button>
                  <button type="button" aria-pressed={mode === "iso"} onClick={() => setMode("iso")}>ISO</button>
                </div>
              </div>
              <div className="field">
                ФС
                <div className="seg">
                  <button type="button" aria-pressed={fileSystem === "auto"} onClick={() => setFileSystem("auto")}>Авто</button>
                  <button type="button" aria-pressed={fileSystem === "fat32"} onClick={() => setFileSystem("fat32")}>FAT32</button>
                  <button type="button" aria-pressed={fileSystem === "ntfs"} onClick={() => setFileSystem("ntfs")}>NTFS</button>
                </div>
              </div>
            </div>

            <label className="check">
              <input type="checkbox" checked={verify} onChange={(e) => setVerify(e.target.checked)} disabled={busy} />
              После DD сверить флешку с SHA-256 образа
            </label>
            {hash ? (
              <p className="banner">
                SHA-256 {hash.sha256.slice(0, 16)}… · MD5 {hash.md5.slice(0, 12)}
                {hash.md5.length > 12 ? "…" : ""}
              </p>
            ) : null}

            <div className="actions">
              <button className="btn ghost" type="button" onClick={() => void refreshDrives()} disabled={busy}>
                Обновить диски
              </button>
              <button className="btn ghost" type="button" onClick={() => void onHash()} disabled={!iso || busy}>
                Проверить образ
              </button>
              {busy ? (
                <button className="btn danger" type="button" onClick={() => void onCancel()}>Стоп</button>
              ) : (
                <button className="btn mango" type="button" onClick={askWrite} disabled={!canWrite}>
                  Начать запись
                </button>
              )}
            </div>
            <div className="progress-row">
              <span>{status}</span>
              <span>{pct}%</span>
            </div>
            <div className="progress">
              <span style={{ ["--p" as string]: String(progress) }} />
            </div>

            <div className="log" ref={logRef}>
              {logs.length === 0 ? <div className="info">Журнал Манго Чанго: сюда пишу, что делаю.</div> : null}
              {logs.map((line, i) => (
                <div key={`${i}-${line.message.slice(0, 12)}`} className={line.level}>
                  {line.message}
                </div>
              ))}
            </div>
          </motion.section>

          <motion.aside
            className="card viz"
            initial={{ opacity: 0, x: 16 }}
            animate={{ opacity: 1, x: 0 }}
            transition={{ delay: 0.18, type: "spring", stiffness: 240, damping: 22 }}
          >
            <div className="ring">
              <svg viewBox="0 0 168 168" aria-hidden>
                <defs>
                  <linearGradient id="mangoArc" x1="0%" y1="0%" x2="100%" y2="0%">
                    <stop offset="0%" stopColor="#4cc9f0" />
                    <stop offset="55%" stopColor="#2f7bff" />
                    <stop offset="100%" stopColor="#ff9f1c" />
                  </linearGradient>
                </defs>
                <circle className="track" cx="84" cy="84" r="70" />
                <circle
                  className="arc"
                  cx="84"
                  cy="84"
                  r="70"
                  strokeDasharray={2 * Math.PI * 70}
                  strokeDashoffset={ringOffset}
                />
              </svg>
              <motion.div
                className="stick"
                style={{ ["--fill" as string]: `${stickFill}%` }}
                animate={{ y: [0, -6, 0] }}
                transition={{ duration: 4.5, repeat: Infinity, ease: "easeInOut" }}
              >
                <div className="stick-fill" />
              </motion.div>
            </div>
            <div className="stick-meta">
              <strong>{drive ? drive.name : "Нет флешки"}</strong>
              {drive ? formatBytes(drive.size) : "Воткни USB и обнови диски"}
            </div>
            <div className="hint-row">
              <motion.span layout className={`hint-pill ${iso ? "live" : ""}`}>
                {iso ? "ISO ок" : "нужен ISO"}
              </motion.span>
              <motion.span layout className={`hint-pill ${drive ? "live" : ""}`}>
                {drive ? "USB ок" : "нужен USB"}
              </motion.span>
              <motion.span layout className={`hint-pill ${phase === "done" ? "live" : ""}`}>
                {phase === "done" ? "готово" : busy ? "в работе" : "idle"}
              </motion.span>
            </div>
            <p className="viz-note">Перед записью введи слово СТЕРЕТЬ.</p>
          </motion.aside>
        </div>
      </GlowScroll>

      <AnimatePresence>
        {confirm && drive && iso ? (
          <motion.div className="modal-bg" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
            <motion.form
              className="modal"
              onSubmit={reallyWrite}
              initial={{ y: 16, opacity: 0, scale: 0.98 }}
              animate={{ y: 0, opacity: 1, scale: 1 }}
              exit={{ y: 10, opacity: 0 }}
              transition={{ type: "spring", stiffness: 280, damping: 24 }}
            >
              <h2>Стереть {drive.name}?</h2>
              <p>
                Всё на {formatBytes(drive.size)} исчезнет. Запишу {iso.name}
                {iso.looksLikeWindows ? " файлами установщика" : " на флешку"}. Чтобы не промахнуться, введи{" "}
                <strong>СТЕРЕТЬ</strong>.
              </p>
              <input type="text" autoFocus value={typed} onChange={(e) => setTyped(e.target.value)} placeholder="СТЕРЕТЬ" />
              <div className="actions">
                <button className="btn ghost" type="button" onClick={() => setConfirm(false)}>Отмена</button>
                <button className="btn danger" type="submit" disabled={typed.trim().toUpperCase() !== "СТЕРЕТЬ"}>
                  Писать
                </button>
              </div>
            </motion.form>
          </motion.div>
        ) : null}
      </AnimatePresence>
    </div>
  );
}
