import { type PointerEvent as ReactPointerEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { runningInTauri } from "./bridge";

export function Titlebar() {
  const desktop = runningInTauri();

  async function win() {
    return getCurrentWindow();
  }

  function onDragStart(e: ReactPointerEvent<HTMLDivElement>) {
    if (!desktop || e.button !== 0) return;
    const el = e.target as HTMLElement | null;
    if (el?.closest(".titlebar-controls")) return;
    e.preventDefault();
    void win().then((w) => w.startDragging());
  }

  return (
    <div
      className="titlebar"
      data-tauri-drag-region={desktop ? "" : undefined}
      onPointerDown={onDragStart}
    >
      <div className="titlebar-brand" data-tauri-drag-region={desktop ? "" : undefined}>
        <span className="titlebar-mango" aria-hidden />
        <span>Манго Чанго</span>
      </div>
      {desktop ? (
        <div className="titlebar-controls" onPointerDown={(e) => e.stopPropagation()}>
          <button type="button" aria-label="Свернуть" onClick={() => void win().then((w) => w.minimize())}>
            <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden>
              <path d="M2 6h8" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
            </svg>
          </button>
          <button type="button" aria-label="На весь экран" onClick={() => void win().then((w) => w.toggleMaximize())}>
            <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden>
              <rect x="2.2" y="2.2" width="7.6" height="7.6" rx="1.2" fill="none" stroke="currentColor" strokeWidth="1.3" />
            </svg>
          </button>
          <button type="button" className="close" aria-label="Закрыть" onClick={() => void win().then((w) => w.close())}>
            <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden>
              <path d="M3 3l6 6M9 3L3 9" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
            </svg>
          </button>
        </div>
      ) : null}
    </div>
  );
}
