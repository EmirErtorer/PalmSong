// Colours between the ways they're written: #rrggbb, red-green-blue 0..255, and hue-saturation-
// value 0..1.
export type Rgb = [number, number, number];
export type Hsv = [number, number, number];

export const toHex = (c: Rgb) => `#${c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}`;

/** Takes #rgb and #rrggbb, with or without the #; null for anything else. */
export function fromHex(text: string): Rgb | null {
  const t = text.trim().replace(/^#/, "");
  const full = t.length === 3 ? [...t].map((c) => c + c).join("") : t;
  if (!/^[0-9a-f]{6}$/i.test(full)) return null;
  return [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16)) as Rgb;
}

export function toHsv([r, g, b]: Rgb): Hsv {
  const v = Math.max(r, g, b);
  const d = v - Math.min(r, g, b);
  const h = !d ? 0 : v === r ? ((g - b) / d + 6) % 6 : v === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h / 6, v ? d / v : 0, v / 255];
}

export function fromHsv([h, s, v]: Hsv): Rgb {
  const part = (n: number) => {
    const k = (n + h * 6) % 6;
    return 255 * v * (1 - s * Math.max(0, Math.min(k, 4 - k, 1)));
  };
  return [part(5), part(3), part(1)].map(Math.round) as Rgb;
}

/** A shell's colour as light: a lamp can't be dark or muddy, so it's as bright and clear as the hue
 *  can be. Greys are white. */
export function asLight(hex: string): Rgb {
  const [h, s] = toHsv(fromHex(hex) ?? [255, 255, 255]);
  return fromHsv([h, s < 0.22 ? 0 : Math.max(0.75, s), 1]);
}
