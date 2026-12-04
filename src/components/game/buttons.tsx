// The four buttons of the game: their colours and shapes, for the canvas and
// for the pages around it.

export interface GameButton {
  name: string;
  /** What it is while drums play. */
  part: string;
  /** A colour of the theme, and the one on top of it. */
  color: string;
  ink: string;
  /** Size of its note, as a share of a lane at the hit line. */
  w: number;
  h: number;
}

export const BUTTONS: GameButton[] = [
  { name: "L2", part: "Kick", color: "--c-bass", ink: "--note-ink-light", w: 0.92, h: 0.27 },
  { name: "Right", part: "Tune goes down", color: "--c-inst", ink: "--note-ink-dark", w: 0.66, h: 0.33 },
  { name: "Square", part: "Tune goes up", color: "--c-voice", ink: "--on-accent", w: 0.54, h: 0.33 },
  { name: "R2", part: "Snare", color: "--c-drums", ink: "--bg", w: 0.92, h: 0.27 },
];

/** The outline of a button around (0, 0). */
export function outline(lane: number, w: number, h: number): string {
  const [x, y] = [w / 2, h / 2];
  const r = Math.min(h * 0.3, 10);
  if (lane === 0 || lane === 3) {
    // A trigger: its top curves to the outer side.
    const big = h * 0.8;
    const [tl, tr] = lane === 0 ? [big, r] : [r, big];
    return `M${-x + tl} ${-y}H${x - tr}Q${x} ${-y} ${x} ${-y + tr}V${y - r}Q${x} ${y} ${x - r} ${y}H${-x + r}Q${-x} ${y} ${-x} ${y - r}V${-y + tl}Q${-x} ${-y} ${-x + tl} ${-y}Z`;
  }
  if (lane === 1) {
    // A D-pad key that points right.
    const tip = h * 0.5;
    return `M${-x + r} ${-y}H${x - tip}L${x} 0L${x - tip} ${y}H${-x + r}Q${-x} ${y} ${-x} ${y - r}V${-y + r}Q${-x} ${-y} ${-x + r} ${-y}Z`;
  }
  return `M${-x + r} ${-y}H${x - r}Q${x} ${-y} ${x} ${-y + r}V${y - r}Q${x} ${y} ${x - r} ${y}H${-x + r}Q${-x} ${y} ${-x} ${y - r}V${-y + r}Q${-x} ${-y} ${-x + r} ${-y}Z`;
}

/** A button as a small picture. */
export function ButtonCap({ lane, size = 64 }: { lane: number; size?: number }) {
  const b = BUTTONS[lane];
  const h = lane === 0 || lane === 3 ? 30 : 34;
  const w = [72, 50, 36, 72][lane];
  return (
    <svg width={size} height={size * 0.52} viewBox="-38 -19 76 40" aria-label={b.name} role="img">
      <path d={outline(lane, w, h)} transform="translate(0 3)" fill={`color-mix(in srgb, var(${b.color}) 55%, #000)`} />
      <path d={outline(lane, w, h)} fill={`var(${b.color})`} />
      {lane === 1 && <path d="M-9 -8L6 0L-9 8Z" fill={`var(${b.ink})`} />}
      {lane === 2 && <rect x="-8" y="-8" width="16" height="16" fill="none" stroke={`var(${b.ink})`} strokeWidth="3.2" />}
      {(lane === 0 || lane === 3) && (
        <text y="5.5" textAnchor="middle" fontSize="16" fontWeight="750" fill={`var(${b.ink})`}>
          {b.name}
        </text>
      )}
    </svg>
  );
}
