// Small interactive controls: slider, segmented control, toggle, cover.
import { motion, useSpring } from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { coverUrl } from "../lib/api";
import { IconNote } from "./Icons";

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
  useEffect(() => {
    pos.set(frac);
  }, [frac, pos]);
  const [p, setP] = useState(frac);
  useEffect(() => pos.on("change", setP), [pos]);

  const setFromX = (clientX: number) => {
    const r = ref.current!.getBoundingClientRect();
    const f = Math.min(1, Math.max(0, (clientX - r.left) / r.width));
    const raw = min + f * (max - min);
    const v = Math.round(raw / step) * step;
    onChange(Math.min(max, Math.max(min, Number(v.toFixed(4)))));
  };

  return (
    <div className="slider" title={hint}>
      <div className="slider-label">{label}</div>
      <div className="slider-value">{format ? format(value) : `${Math.round(frac * 100)}%`}</div>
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
          if (e.key === "ArrowLeft") onChange(Math.max(min, value - step * 5));
          if (e.key === "ArrowRight") onChange(Math.min(max, value + step * 5));
        }}
        tabIndex={0}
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
}) {
  const { value, options, onChange, big, hot, id } = props;
  return (
    <div className={`seg ${big ? "big" : ""}`}>
      {options.map((o) => (
        <button key={o.value} className={o.value === value ? "on" : ""} onClick={() => onChange(o.value)}>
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

export function Toggle({ on, onChange }: { on: boolean; onChange: (v: boolean) => void }) {
  return (
    <button className={`toggle ${on ? "on" : ""}`} onClick={() => onChange(!on)} role="switch" aria-checked={on}>
      <motion.div
        className="toggle-knob"
        animate={{ x: on ? 16 : 0 }}
        transition={{ type: "spring", stiffness: 700, damping: 35 }}
      />
    </button>
  );
}

export function Cover({ path, size, radius }: { path: string | null | undefined; size?: number; radius?: number }) {
  const [failed, setFailed] = useState(false);
  useLayoutEffect(() => setFailed(false), [path]);
  const url = coverUrl(path);
  const style = size ? { width: size, height: size, borderRadius: radius } : undefined;
  if (!url || failed) {
    return (
      <div className="cover" style={style}>
        <IconNote />
      </div>
    );
  }
  return <img className="cover" style={style} src={url} onError={() => setFailed(true)} draggable={false} />;
}

/** Calls `f(dt)` every animation frame while mounted. */
export function useFrame(f: (dt: number, now: number) => void) {
  const ref = useRef(f);
  ref.current = f;
  useEffect(() => {
    let raf = 0;
    let last = performance.now();
    const loop = (now: number) => {
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      ref.current(dt, now);
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, []);
}
