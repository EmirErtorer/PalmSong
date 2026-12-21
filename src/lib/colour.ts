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

/** Red, green and blue as amounts of light, 0..1. */
const linear = (hex: string) => (fromHex(hex) ?? [0, 0, 0]).map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));

/** How light a colour looks (0..1), and how far it leans to green-red and blue-yellow (OKLab):
 *  steps of the same size look the same size, whatever the hue. */
export type Lab = [number, number, number];

export function toLab(hex: string): Lab {
  const [r, g, b] = linear(hex);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
}

export function fromLab([L, a, b]: Lab): string {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const rgb = [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s];
  return toHex(rgb.map((v) => 255 * Math.min(1, Math.max(0, v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055))) as Rgb);
}

/** The same colour at another lightness. */
export function atLight(hex: string, light: number): string {
  const [, a, b] = toLab(hex);
  return fromLab([light, a, b]);
}

/** How well two colours stand apart, 1..21 (WCAG). Small text needs 4.5, big shapes 3. */
export function contrast(a: string, b: string): number {
  const bright = (hex: string) => {
    const [r, g, bl] = linear(hex);
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [lo, hi] = [bright(a), bright(b)].sort((x, y) => x - y);
  return (hi + 0.05) / (lo + 0.05);
}
