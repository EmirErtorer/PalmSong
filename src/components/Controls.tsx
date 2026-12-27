// Small interactive controls: slider, segmented control, toggle, cover.
import { motion, useReducedMotion, useSpring } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { coverUrl, smallCoverUrl } from "../lib/api";
import { IconBack, IconChevron, IconEyeOff, IconNote } from "./Icons";
import { percent, rtl, tx } from "../i18n";

/** Makes a plain element work like a button, with the keyboard too. */
export const clickable = (f: () => void) => ({
  role: "button",
  tabIndex: 0,
  onClick: f,
  onKeyDown: (e: KeyboardEvent) => {
    // A button inside it has its own keys.
    if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    e.stopPropagation();
    f();
  },
});

/** In a list: the arrow keys go to the row above or below. */
export function listKeys(e: KeyboardEvent) {
  const d = { ArrowDown: "nextElementSibling", ArrowUp: "previousElementSibling" }[e.key] as "nextElementSibling" | undefined;
  const row = (e.target as HTMLElement).closest("[data-id]");
  if (!d || !row) return;
  e.preventDefault();
  const to = row[d];
  if (to instanceof HTMLElement && to.dataset.id) to.focus();
}

export function Slider(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  format?: (v: number) => string;
  onChange: (v: number) => void;
  hint?: string;
}) {
  const { label, value, min, max, step = 0.01, format, onChange, hint } = props;
  const ref = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState(false);
  const frac = (value - min) / (max - min);
  const pos = useSpring(frac, { stiffness: 700, damping: 45 });
  const still = useReducedMotion();
  useEffect(() => {
    if (still) pos.jump(frac);
    else pos.set(frac);
  }, [frac, pos, still]);
  const [p, setP] = useState(frac);
  useEffect(() => pos.on("change", setP), [pos]);

  const setFromX = (clientX: number) => {
    const r = ref.current!.getBoundingClientRect();
    const f = Math.min(1, Math.max(0, (rtl ? r.right - clientX : clientX - r.left) / r.width));
    const raw = min + f * (max - min);
    const v = Math.round(raw / step) * step;
    onChange(Math.min(max, Math.max(min, Number(v.toFixed(4)))));
  };

  const text = format ? format(value) : percent(frac);
  return (
    <div className="slider" title={hint}>
      <div className="slider-label">{label}</div>
      <div className="slider-value">{text}</div>
      <div
        className="slider-track"
        ref={ref}
        onPointerDown={(e) => {
          (e.target as HTMLElement).setPointerCapture(e.pointerId);
          setDrag(true);
          setFromX(e.clientX);
        }}
        onPointerMove={(e) => drag && setFromX(e.clientX)}
        onPointerUp={() => setDrag(false)}
        onPointerCancel={() => setDrag(false)}
        onKeyDown={(e) => {
          const d = { ArrowLeft: rtl ? 5 : -5, ArrowDown: -5, ArrowRight: rtl ? -5 : 5, ArrowUp: 5 }[e.key];
          if (!d) return;
          e.preventDefault();
          onChange(Math.min(max, Math.max(min, Number((value + step * d).toFixed(4)))));
        }}
        tabIndex={0}
        role="slider"
        aria-label={label}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={value}
        aria-valuetext={text}
      >
        <div className="slider-rail" />
        <div className="slider-fill" style={{ width: `${p * 100}%` }} />
        <motion.div
          className="slider-thumb"
          style={{ left: `${p * 100}%` }}
          animate={{ scale: drag ? 1.25 : 1 }}
          transition={{ type: "spring", stiffness: 600, damping: 30 }}
        />
      </div>
    </div>
  );
}

export function Segmented<T extends string>(props: {
  value: T;
  options: { value: T; label: ReactNode }[];
  onChange: (v: T) => void;
  big?: boolean;
  hot?: boolean;
  id: string;
  /** What's chosen here, for screen readers. */
  label?: string;
}) {
  const { value, options, onChange, big, hot, id, label } = props;
  return (
    <div className={`seg ${big ? "big" : ""}`} role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <button key={o.value} role="radio" aria-checked={o.value === value} className={o.value === value ? "on" : ""} onClick={() => onChange(o.value)}>
          {o.value === value && (
            <motion.div
              layoutId={`seg-${id}`}
              className={`pill ${hot ? "hot" : ""}`}
              transition={{ type: "spring", stiffness: 500, damping: 38 }}
            />
          )}
          <span>{o.label}</span>
        </button>
      ))}
    </div>
  );
}

export function Toggle({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button className={`toggle ${on ? "on" : ""}`} onClick={() => onChange(!on)} role="switch" aria-checked={on} aria-label={label}>
      <motion.div
        className="toggle-knob"
        animate={{ x: on ? 16 : 0 }}
        transition={{ type: "spring", stiffness: 700, damping: 35 }}
      />
    </button>
  );
}

/** A cover. Sized ones, and those marked `small`, load a small copy that's sharp at their size.
 *  Big ones have a card's corners, small ones a button's; `round` is for people. */
export function Cover({ path, size, round, small = size }: { path: string | null | undefined; size?: number; round?: boolean; small?: number }) {
  // The small copy, then the cover itself, then a note.
  const [step, setStep] = useState(0);
  useLayoutEffect(() => setStep(0), [path]);
  const urls = path ? [...(small ? [smallCoverUrl(path, small <= 60 ? 120 : 500)] : []), coverUrl(path)!] : [];
  const url = urls[step];
  const style = size ? { width: size, height: size, borderRadius: round ? "50%" : size >= 100 ? "var(--radius-lg)" : undefined } : undefined;
  if (!url) {
    return (
      <div className="cover" style={style}>
        <IconNote />
      </div>
    );
  }
  return <img className="cover" style={style} src={url} onError={() => setStep(step + 1)} draggable={false} decoding="async" />;
}

/** Whether a part of the page is hidden, remembered under `key`. `first` is how it is until then. */
export function useHidden(key: string, first = false): [boolean, () => void] {
  const [hidden, setHidden] = useState(() => (localStorage.getItem(key) ?? (first ? "1" : "0")) === "1");
  const toggle = () => {
    localStorage.setItem(key, hidden ? "0" : "1");
    setHidden(!hidden);
  };
  return [hidden, toggle];
}

/** Hides a part of the page; while it's hidden, the same pill carries its
 *  `name` and brings it back. */
export function HideButton({ hidden, onToggle, name, title }: { hidden: boolean; onToggle: () => void; name: ReactNode; title: string }) {
  return (
    <button className="lyrics-toggle hide-btn" onClick={onToggle} title={title} aria-expanded={!hidden}>
      {hidden ? (
        name
      ) : (
        <>
          <IconEyeOff />
          <span>{tx("Hide")}</span>
        </>
      )}
    </button>
  );
}

/** A key, or a button of the controller. */
export const Key = ({ children }: { children: ReactNode }) => <kbd>{children}</kbd>;

/** Back to the page above (an album to Albums, a playlist to Playlists). */
export function BackButton({ to, onClick }: { to: string; onClick: () => void }) {
  return (
    <button className="btn back-btn" onClick={onClick} title={tx("Back to {to}", { to })}>
      <IconBack /> {to}
    </button>
  );
}

// Things over the page that belong to whatever opened them: a click in one
// (a menu, a sheet, a confirm box) is not a click away.
const OVER = ".menu, .sheet-backdrop, .confirm-backdrop, .toasts";

/** Close a menu, popover or panel on a click outside it or on Esc. `inside`: the panel and the
 *  button that opens it, as refs or CSS selectors. `gone`: also when the window loses focus or
 *  resizes (menus placed at the pointer). */
export function useDismiss(open: boolean, close: () => void, inside: (RefObject<HTMLElement | null> | string)[], gone = false) {
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => {
      const t = e.target as Element | null;
      if (!t || t.closest?.(OVER) || inside.some((r) => (typeof r === "string" ? t.closest?.(r) : r.current?.contains(t)))) return;
      latest.current();
    };
    const esc = (e: globalThis.KeyboardEvent) => {
      // A sheet on top takes its own Esc first.
      if (e.key === "Escape" && !e.defaultPrevented && !document.querySelector(".sheet-backdrop, .confirm-backdrop")) latest.current();
    };
    const lost = () => latest.current();
    document.addEventListener("mousedown", away, true);
    document.addEventListener("keydown", esc);
    if (gone) {
      window.addEventListener("blur", lost);
      window.addEventListener("resize", lost);
    }
    return () => {
      document.removeEventListener("mousedown", away, true);
      document.removeEventListener("keydown", esc);
      window.removeEventListener("blur", lost);
      window.removeEventListener("resize", lost);
    };
  }, [open, gone]);
}

/** One setting on a card: its name, what it does, and its control. */
export function Row({ title, sub, children }: { title: ReactNode; sub: ReactNode; children?: ReactNode }) {
  return (
    <div className="setting">
      <div className="setting-text">
        <div className="setting-title">{title}</div>
        <div className="setting-sub">{sub}</div>
      </div>
      {children}
    </div>
  );
}

/** A row that opens to show more under it. */
export function FoldRow({ title, sub, value, children }: { title: ReactNode; sub: ReactNode; value?: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <div className={`setting fold-row ${open ? "" : "folded"}`}>
        <div className="setting-text">
          <button className="fold-row-toggle" onClick={() => setOpen(!open)} aria-expanded={open}>
            <div className="setting-title">{title}</div>
          </button>
          <div className="setting-sub">{sub}</div>
        </div>
        {value}
        <span className="fold-arrow">
          <IconChevron />
        </span>
      </div>
      {open && <div className="fold-row-inside">{children}</div>}
    </>
  );
}

/** A small button on a row that has a click of its own. */
export function RowButton({ title, className, onClick, children }: { title: string; className: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      className={className}
      title={title}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
    >
      {children}
    </button>
  );
}
