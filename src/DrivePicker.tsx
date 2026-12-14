import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { formatBytes } from "./bridge";
import type { Drive } from "./types";

type Props = {
  drives: Drive[];
  driveId: string;
  disabled?: boolean;
  onChange: (id: string) => void;
};

export function DrivePicker({ drives, driveId, disabled, onChange }: Props) {
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const selected = drives.find((d) => d.id === driveId);

  useEffect(() => {
    function onDoc(e: MouseEvent) {
      if (!wrap.current?.contains(e.target as Node)) setOpen(false);
    }
    document.addEventListener("mousedown", onDoc);
    return () => document.removeEventListener("mousedown", onDoc);
  }, []);

  useEffect(() => {
    if (disabled) setOpen(false);
  }, [disabled]);

  return (
    <div className={`drive-picker ${open ? "open" : ""}`} ref={wrap}>
      <span className="field-label">Устройство</span>
      <button
        type="button"
        className="drive-trigger"
        disabled={disabled}
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <span className="drive-trigger-text">
          <strong>{selected ? selected.name : "USB не найдена"}</strong>
          <em>{selected ? formatBytes(selected.size) : "Воткни флешку и обнови диски"}</em>
        </span>
        <motion.span
          className="drive-chevron"
          animate={{ rotate: open ? 180 : 0 }}
          transition={{ type: "spring", stiffness: 380, damping: 24 }}
          aria-hidden
        >
          ▾
        </motion.span>
      </button>

      <AnimatePresence>
        {open ? (
          <motion.div
            className="drive-menu"
            initial={{ opacity: 0, y: -10, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -8, scale: 0.97 }}
            transition={{ type: "spring", stiffness: 420, damping: 30, mass: 0.7 }}
          >
            <div className="drive-menu-inner">
              {drives.length === 0 ? (
                <div className="drive-empty">USB пока нет. Обнови диски.</div>
              ) : (
                drives.map((d, i) => (
                  <motion.button
                    key={d.id}
                    type="button"
                    className={`drive-option ${d.id === driveId ? "active" : ""}`}
                    initial={{ opacity: 0, x: -8 }}
                    animate={{ opacity: 1, x: 0 }}
                    transition={{ delay: 0.03 * i }}
                    onClick={() => {
                      onChange(d.id);
                      setOpen(false);
                    }}
                  >
                    <span className="drive-dot" />
                    <span>
                      <strong>{d.name}</strong>
                      <em>
                        {formatBytes(d.size)}
                        {d.mounted ? " · смонтирован" : ""}
                      </em>
                    </span>
                  </motion.button>
                ))
              )}
            </div>
          </motion.div>
        ) : null}
      </AnimatePresence>
    </div>
  );
}
