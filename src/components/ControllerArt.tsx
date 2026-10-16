// A generic gamepad drawing whose grips glow with the actual haptic output
// (left/right actuator levels). Updated every frame through refs.
import { useRef } from "react";
import { meters } from "../lib/store";
import { useFrame } from "./Controls";

const BODY =
  "M190 62C230 52 370 52 410 62C470 70 515 95 535 150C560 215 575 290 560 335C548 368 505 372 485 345C462 312 440 268 405 255C360 240 240 240 195 255C160 268 138 312 115 345C95 372 52 368 40 335C25 290 40 215 65 150C85 95 130 70 190 62Z";

export function ControllerArt({ active, triggers }: { active: boolean; triggers: boolean }) {
  const glowL = useRef<SVGGElement>(null);
  const glowR = useRef<SVGGElement>(null);
  const ringL = useRef<SVGCircleElement>(null);
  const ringR = useRef<SVGCircleElement>(null);
  const bar = useRef<SVGGElement>(null);
  const trigL = useRef<SVGPathElement>(null);
  const trigR = useRef<SVGPathElement>(null);
  const body = useRef<SVGGElement>(null);
  const ring = useRef({ l: 0, r: 0 });

  useFrame((dt) => {
    const m = meters.smooth;
    const l = Math.min(1, m.out_l * 1.6);
    const r = Math.min(1, m.out_r * 1.6);
    const k = Math.min(1, m.kick);
    const set = (el: SVGGElement | null, v: number) => {
      if (!el) return;
      el.style.opacity = String(0.08 + 0.92 * v);
      el.style.transform = `scale(${0.85 + 0.35 * v})`;
    };
    set(glowL.current, l);
    set(glowR.current, r);
    // Expanding rings on hits.
    const rr = ring.current;
    if (k > 0.55 && rr.l > 0.6) rr.l = 0;
    if (k > 0.55 && rr.r > 0.6) rr.r = 0;
    rr.l = Math.min(1, rr.l + dt * 2.2);
    rr.r = Math.min(1, rr.r + dt * 2.2);
    for (const [el, t, lvl] of [
      [ringL.current, rr.l, l],
      [ringR.current, rr.r, r],
    ] as const) {
      if (!el) continue;
      el.setAttribute("r", String(30 + t * 70));
      el.style.opacity = String((1 - t) * 0.7 * Math.max(0.25, lvl));
    }
    if (bar.current) bar.current.style.opacity = String(0.25 + 0.75 * Math.max(l, r));
    const tv = triggers ? Math.max(0.15, k) : 0.08;
    if (trigL.current) trigL.current.style.opacity = String(tv);
    if (trigR.current) trigR.current.style.opacity = String(tv);
    if (body.current) {
      const shake = (l + r) * 0.6 * (active ? 1 : 0);
      body.current.style.transform = `translate(${(Math.random() - 0.5) * shake}px, ${(Math.random() - 0.5) * shake}px)`;
    }
  });

  return (
    <svg viewBox="0 0 600 390" width="560" style={{ maxWidth: "92%", overflow: "visible" }}>
      <defs>
        <radialGradient id="grip-glow" cx="0.5" cy="0.5" r="0.5">
          <stop offset="0" stopColor="#ff5fd2" stopOpacity="0.95" />
          <stop offset="0.45" stopColor="#a855f7" stopOpacity="0.55" />
          <stop offset="1" stopColor="#7c3aed" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="hot-line" x1="0" x2="1">
          <stop offset="0" stopColor="#8b5cf6" />
          <stop offset="0.55" stopColor="#ec4899" />
          <stop offset="1" stopColor="#fb923c" />
        </linearGradient>
        <linearGradient id="body-fill" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="var(--surface-2)" />
          <stop offset="1" stopColor="var(--surface)" />
        </linearGradient>
        <filter id="soft" x="-50%" y="-50%" width="200%" height="200%">
          <feGaussianBlur stdDeviation="14" />
        </filter>
        <clipPath id="body-clip">
          <path d={BODY} />
        </clipPath>
      </defs>

      {/* triggers */}
      <path ref={trigL} d="M120 70c6-26 30-38 62-36l8 22c-26 2-48 8-70 14Z" fill="url(#hot-line)" style={{ opacity: 0.08, transition: "opacity 60ms" }} />
      <path ref={trigR} d="M480 70c-6-26-30-38-62-36l-8 22c26 2 48 8 70 14Z" fill="url(#hot-line)" style={{ opacity: 0.08, transition: "opacity 60ms" }} />

      <g ref={body}>
        {/* glows sit inside the body */}
        <g clipPath="url(#body-clip)">
          <path d={BODY} fill="url(#body-fill)" />
          <g ref={glowL} style={{ transformOrigin: "100px 285px", opacity: 0.08 }}>
            <ellipse cx="100" cy="285" rx="110" ry="125" fill="url(#grip-glow)" filter="url(#soft)" />
          </g>
          <g ref={glowR} style={{ transformOrigin: "500px 285px", opacity: 0.08 }}>
            <ellipse cx="500" cy="285" rx="110" ry="125" fill="url(#grip-glow)" filter="url(#soft)" />
          </g>
        </g>
        <path d={BODY} fill="none" stroke="var(--line-strong)" strokeWidth="1.5" />

        {/* touchpad with light strips */}
        <rect x="222" y="70" width="156" height="84" rx="16" fill="var(--surface)" stroke="var(--line)" />
        <g ref={bar} style={{ opacity: 0.25 }}>
          <path d="M226 82c-2 22 0 46 6 64" stroke="url(#hot-line)" strokeWidth="4" strokeLinecap="round" fill="none" />
          <path d="M374 82c2 22 0 46-6 64" stroke="url(#hot-line)" strokeWidth="4" strokeLinecap="round" fill="none" />
        </g>

        {/* d-pad */}
        <g fill="var(--surface-2)" stroke="var(--line)">
          <rect x="158" y="118" width="22" height="64" rx="6" />
          <rect x="137" y="139" width="64" height="22" rx="6" />
        </g>
        {/* face buttons (plain) */}
        <g fill="var(--surface-2)" stroke="var(--line)">
          <circle cx="430" cy="118" r="12" />
          <circle cx="430" cy="182" r="12" />
          <circle cx="398" cy="150" r="12" />
          <circle cx="462" cy="150" r="12" />
        </g>
        {/* sticks */}
        <g>
          <circle cx="238" cy="214" r="30" fill="var(--surface)" stroke="var(--line)" />
          <circle cx="238" cy="214" r="20" fill="var(--surface-2)" />
          <circle cx="362" cy="214" r="30" fill="var(--surface)" stroke="var(--line)" />
          <circle cx="362" cy="214" r="20" fill="var(--surface-2)" />
        </g>
        <circle cx="300" cy="196" r="9" fill="var(--surface-2)" stroke="var(--line)" />
      </g>

      {/* rings */}
      <circle ref={ringL} cx="100" cy="290" r="30" fill="none" stroke="url(#hot-line)" strokeWidth="2" style={{ opacity: 0 }} />
      <circle ref={ringR} cx="500" cy="290" r="30" fill="none" stroke="url(#hot-line)" strokeWidth="2" style={{ opacity: 0 }} />
    </svg>
  );
}
