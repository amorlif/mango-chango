import {
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";

type Thumb = { top: number; height: number; visible: boolean };

export function GlowScroll({ children }: { children: ReactNode }) {
  const viewRef = useRef<HTMLDivElement>(null);
  const railRef = useRef<HTMLDivElement>(null);
  const [thumb, setThumb] = useState<Thumb>({ top: 0, height: 0, visible: false });
  const drag = useRef<{ y: number; top: number } | null>(null);

  const measure = useCallback(() => {
    const el = viewRef.current;
    const rail = railRef.current;
    if (!el) return;
    const { scrollTop, scrollHeight, clientHeight } = el;
    const overflow = scrollHeight - clientHeight;
    if (overflow <= 2) {
      setThumb((prev) => (prev.visible ? { top: 0, height: 0, visible: false } : prev));
      return;
    }
    const track = rail?.clientHeight || Math.max(0, clientHeight - 24);
    const height = Math.min(track, Math.max(52, (clientHeight / scrollHeight) * track));
    const max = Math.max(0, track - height);
    const top = max > 0 ? (scrollTop / overflow) * max : 0;
    setThumb({ top, height, visible: true });
  }, []);

  useEffect(() => {
    measure();
    const el = viewRef.current;
    if (!el) return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    if (railRef.current) ro.observe(railRef.current);
    const mo = new MutationObserver(measure);
    mo.observe(el, { childList: true, subtree: true, characterData: true });
    window.addEventListener("resize", measure);
    return () => {
      ro.disconnect();
      mo.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [measure, thumb.visible]);

  function scrollFromThumbTop(nextTop: number) {
    const el = viewRef.current;
    const rail = railRef.current;
    if (!el || !rail) return;
    const overflow = el.scrollHeight - el.clientHeight;
    if (overflow <= 0) return;
    const track = rail.clientHeight;
    const max = Math.max(0, track - thumb.height);
    const clamped = Math.min(max, Math.max(0, nextTop));
    el.scrollTop = max > 0 ? (clamped / max) * overflow : 0;
  }

  function onThumbDown(e: ReactPointerEvent<HTMLDivElement>) {
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { y: e.clientY, top: thumb.top };
  }

  function onThumbMove(e: ReactPointerEvent<HTMLDivElement>) {
    if (!drag.current) return;
    scrollFromThumbTop(drag.current.top + (e.clientY - drag.current.y));
  }

  function onThumbUp(e: ReactPointerEvent<HTMLDivElement>) {
    drag.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  }

  function onRailDown(e: ReactPointerEvent<HTMLDivElement>) {
    if ((e.target as HTMLElement).dataset.thumb != null) return;
    const rect = e.currentTarget.getBoundingClientRect();
    scrollFromThumbTop(e.clientY - rect.top - thumb.height / 2);
  }

  return (
    <main className="main glow-scroll">
      <div className="glow-scroll-viewport" ref={viewRef} onScroll={measure}>
        {children}
      </div>
      <div
        className={`glow-scroll-rail${thumb.visible ? " is-on" : ""}`}
        ref={railRef}
        onPointerDown={thumb.visible ? onRailDown : undefined}
        aria-hidden
      >
        {thumb.visible ? (
          <div
            data-thumb
            className="glow-scroll-thumb"
            style={{ height: thumb.height, transform: `translateY(${thumb.top}px)` }}
            onPointerDown={onThumbDown}
            onPointerMove={onThumbMove}
            onPointerUp={onThumbUp}
            onPointerCancel={onThumbUp}
          />
        ) : null}
      </div>
    </main>
  );
}
