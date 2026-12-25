// The four lanes of the game and the button and key that play them. A lane keeps its colour and
// its place; its notes take the shape of whatever plays it, so the screen shows the
// button to press.
import { useStore } from "../../lib/store";
import type { Parts } from "../../lib/game";
import { tx, txc } from "../../i18n";
import { os } from "../../lib/os";

const metaName = os === "mac" ? "⌘" : os === "windows" ? "Win" : "Super";

export interface Lane {
  /** A colour of the theme, and the one on top of it. */
  color: string;
  ink: string;
}

export const LANES: Lane[] = [
  { color: "--c-bass", ink: "--note-ink-light" },
  { color: "--c-inst", ink: "--note-ink-dark" },
  { color: "--c-voice", ink: "--on-accent" },
  { color: "--c-drums", ink: "--bg" },
];

const TUNE = [tx("Low"), tx("Lower middle"), tx("Upper middle"), tx("High")];
/** What each lane is in the song, by what's played. */
export const LANE_PARTS: Record<Parts, string[]> = {
  drums: [tx("Kick"), tx("Hi-hat after kick"), tx("Hi-hat after snare"), tx("Snare")],
  band: [tx("Kick"), tx("Tune goes down"), tx("Tune goes up"), tx("Snare")],
  instruments: TUNE,
  voice: TUNE,
};

export type PadButton = "l2" | "r2" | "l1" | "r1" | "square" | "cross" | "circle" | "triangle" | "up" | "right" | "down" | "left" | "l3" | "r3";

/** Each button: its name, and where it is in `MeterFrame.buttons` (a bit,
 * or D-pad hat positions). */
export const PAD: Record<PadButton, { label: string; bit?: number; hat?: number[] }> = {
  l2: { label: "L2", bit: 6 },
  r2: { label: "R2", bit: 7 },
  l1: { label: "L1", bit: 4 },
  r1: { label: "R1", bit: 5 },
  square: { label: txc("PlayStation button", "Square"), bit: 0 },
  cross: { label: txc("PlayStation button", "Cross"), bit: 1 },
  circle: { label: txc("PlayStation button", "Circle"), bit: 2 },
  triangle: { label: txc("PlayStation button", "Triangle"), bit: 3 },
  up: { label: txc("D-pad", "Up"), hat: [0] },
  right: { label: txc("D-pad", "Right"), hat: [2] },
  down: { label: txc("D-pad", "Down"), hat: [4] },
  left: { label: txc("D-pad", "Left"), hat: [6] },
  l3: { label: "L3", bit: 10 },
  r3: { label: "R3", bit: 11 },
};

export const DEFAULT_PAD: PadButton[] = ["l2", "right", "square", "r2"];
export const DEFAULT_KEYS = ["KeyD", "KeyF", "KeyJ", "KeyK"];

/** The button just pressed in a `MeterFrame.buttons` mask, if any. */
export function padPressed(now: number, before: number): PadButton | null {
  const hat = (m: number) => (m >> 16) & 15;
  for (const [id, b] of Object.entries(PAD) as [PadButton, (typeof PAD)[PadButton]][]) {
    const on = (m: number) => (b.bit != null ? ((m >> b.bit) & 1) === 1 : b.hat!.includes(hat(m)));
    if (on(now) && !on(before)) return id;
  }
  return null;
}

/** A key's name as printed on it. */
export function keyName(code: string): string {
  if (code.startsWith("Key")) return code.slice(3);
  if (code.startsWith("Digit")) return code.slice(5);
  if (code.startsWith("Numpad")) return tx("Num {key}", { key: code.slice(6) });
  const names: Record<string, string> = {
    ArrowLeft: "←",
    ArrowRight: "→",
    ArrowUp: "↑",
    ArrowDown: "↓",
    Semicolon: ";",
    Quote: "'",
    Comma: ",",
    Period: ".",
    Slash: "/",
    Backslash: "\\",
    BracketLeft: "[",
    BracketRight: "]",
    Minus: "-",
    Equal: "=",
    Backquote: "`",
    ShiftLeft: tx("Left Shift"),
    ShiftRight: tx("Right Shift"),
    ControlLeft: tx("Left Ctrl"),
    ControlRight: tx("Right Ctrl"),
    AltLeft: tx("Left Alt"),
    AltRight: tx("Right Alt"),
    MetaLeft: tx("Left {key}", { key: metaName }),
    MetaRight: tx("Right {key}", { key: metaName }),
    Enter: tx("Return"),
    Tab: tx("Tab"),
    CapsLock: tx("Caps"),
  };
  return names[code] ?? code;
}

/** Keys that stay for the game itself: pausing and leaving. */
export const RESERVED_KEYS = new Set(["Space", "Escape"]);

/** How a lane's notes look: the shape and symbol of what plays them. */
export type Look =
  | { kind: "trigger"; label: string; side: -1 | 1 }
  | { kind: "dpad"; dir: "up" | "right" | "down" | "left" }
  | { kind: "face"; face: "square" | "cross" | "circle" | "triangle" }
  | { kind: "cap"; label: string };

export function padLook(b: PadButton): Look {
  if (b === "l1" || b === "l2" || b === "r1" || b === "r2") return { kind: "trigger", label: PAD[b].label, side: b[0] === "l" ? -1 : 1 };
  if (b === "up" || b === "right" || b === "down" || b === "left") return { kind: "dpad", dir: b };
  if (b === "square" || b === "cross" || b === "circle" || b === "triangle") return { kind: "face", face: b };
  return { kind: "cap", label: PAD[b].label };
}

const keyLook = (code: string): Look => ({ kind: "cap", label: keyName(code) });

/** Size of a note, as a share of a lane at the hit line. */
export function lookSize(look: Look): [number, number] {
  if (look.kind === "trigger") return [0.92, 0.27];
  if (look.kind === "dpad") return [0.66, 0.33];
  if (look.kind === "face") return [0.54, 0.33];
  return [Math.min(0.92, 0.5 + 0.06 * look.label.length), 0.33];
}

/** The lanes' controller buttons and keys, from the settings. */
export function useBindings(): { pad: PadButton[]; keys: string[] } {
  const g = useStore((s) => s.settings?.game);
  const pad = g?.buttons?.length === 4 ? (g.buttons as PadButton[]) : DEFAULT_PAD;
  const keys = g?.keys?.length === 4 ? g.keys : DEFAULT_KEYS;
  return { pad, keys };
}

/** How the lanes look now: as the controller's buttons while one is
 * connected, as keys otherwise. */
export function useLooks(): Look[] {
  const { pad, keys } = useBindings();
  const connected = useStore((s) => !!s.device?.connected);
  return connected ? pad.map(padLook) : keys.map(keyLook);
}

/** The outline of a note around (0, 0). */
export function outline(look: Look, w: number, h: number): string {
  const [x, y] = [w / 2, h / 2];
  const r = Math.min(h * 0.3, 10);
  if (look.kind === "trigger") {
    // A trigger: its top curves to the outer side.
    const big = h * 0.8;
    const [tl, tr] = look.side < 0 ? [big, r] : [r, big];
    return `M${-x + tl} ${-y}H${x - tr}Q${x} ${-y} ${x} ${-y + tr}V${y - r}Q${x} ${y} ${x - r} ${y}H${-x + r}Q${-x} ${y} ${-x} ${y - r}V${-y + tl}Q${-x} ${-y} ${-x + tl} ${-y}Z`;
  }
  if (look.kind === "dpad" && (look.dir === "right" || look.dir === "left")) {
    // A D-pad key pointing its way.
    const tip = h * 0.5;
    const s = look.dir === "right" ? 1 : -1;
    const X = (v: number) => v * s;
    return `M${X(-x + r)} ${-y}H${X(x - tip)}L${X(x)} 0L${X(x - tip)} ${y}H${X(-x + r)}Q${X(-x)} ${y} ${X(-x)} ${y - r}V${-y + r}Q${X(-x)} ${-y} ${X(-x + r)} ${-y}Z`;
  }
  return `M${-x + r} ${-y}H${x - r}Q${x} ${-y} ${x} ${-y + r}V${y - r}Q${x} ${y} ${x - r} ${y}H${-x + r}Q${-x} ${y} ${-x} ${y - r}V${-y + r}Q${-x} ${-y} ${-x + r} ${-y}Z`;
}

/** The symbol on a note of height `h`, around (0, 0), as SVG path data
 * (strokes for faces, a filled triangle for arrows); null for a label. */
export function symbol(look: Look, h: number): { d: string; fill: boolean } | null {
  const r = h * 0.2;
  if (look.kind === "dpad") {
    const a = h * 0.24;
    const right = `M${-a * 1.2} ${-a}L${a * 0.8} 0L${-a * 1.2} ${a}Z`;
    const turn = { right: 0, down: 90, left: 180, up: 270 }[look.dir];
    const rad = (turn * Math.PI) / 180;
    const pts = [
      [-a * 1.2, -a],
      [a * 0.8, 0],
      [-a * 1.2, a],
    ].map(([px, py]) => [px * Math.cos(rad) - py * Math.sin(rad), px * Math.sin(rad) + py * Math.cos(rad)]);
    return { d: turn ? `M${pts.map((p) => p.join(" ")).join("L")}Z` : right, fill: true };
  }
  if (look.kind === "face") {
    if (look.face === "square") return { d: `M${-r * 1.15} ${-r}h${r * 2.3}v${r * 2}h${-r * 2.3}Z`, fill: false };
    if (look.face === "cross") return { d: `M${-r} ${-r}L${r} ${r}M${r} ${-r}L${-r} ${r}`, fill: false };
    if (look.face === "circle") return { d: `M${-r * 1.1} 0a${r * 1.1} ${r * 1.1} 0 1 0 ${r * 2.2} 0a${r * 1.1} ${r * 1.1} 0 1 0 ${-r * 2.2} 0`, fill: false };
    return { d: `M0 ${-r * 1.15}L${r * 1.2} ${r * 0.9}H${-r * 1.2}Z`, fill: false };
  }
  return null;
}

/** What a look says in words, for screen readers and titles. */
function lookName(look: Look) {
  if (look.kind === "dpad") return tx("D-pad {dir}", { dir: PAD[look.dir].label });
  if (look.kind === "trigger" || look.kind === "cap") return look.label;
  return PAD[look.face].label;
}

/** A lane's button as a small picture. */
export function ButtonCap({ lane, look, size = 64 }: { lane: number; look: Look; size?: number }) {
  const b = LANES[lane];
  const [sw] = lookSize(look);
  const [w, h] = [Math.min(72, 78 * sw), look.kind === "trigger" ? 30 : 34];
  const sym = symbol(look, h);
  const label = look.kind === "trigger" || look.kind === "cap" ? look.label : null;
  return (
    <svg width={size} height={size * 0.52} viewBox="-38 -19 76 40" aria-label={lookName(look)} role="img">
      <path d={outline(look, w, h)} transform="translate(0 3)" fill={`color-mix(in srgb, var(${b.color}) 55%, #000)`} />
      <path d={outline(look, w, h)} fill={`var(${b.color})`} />
      {sym && <path d={sym.d} fill={sym.fill ? `var(${b.ink})` : "none"} stroke={sym.fill ? "none" : `var(${b.ink})`} strokeWidth="3.2" strokeLinejoin="round" />}
      {label && (
        <text y="5.5" textAnchor="middle" fontSize={label.length > 3 ? 11 : 16} fontWeight="750" fill={`var(${b.ink})`}>
          {label}
        </text>
      )}
    </svg>
  );
}
