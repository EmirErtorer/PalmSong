// The Cover theme: the app in the colours of the cover of what plays.
import { coverUrl, smallCoverUrl } from "./api";
import { atLight, fromLab, toHex, toLab, type Lab } from "./colour";
import { coverOn, onColours, setCoverColours, type Chosen } from "./colours";
import { loadImage } from "./shareCard";
import { getState, subscribe } from "./store";

const SIDE = 40;
/** Hues are counted in this many groups. */
const GROUPS = 18;

/** The strongest colour of a picture, and the next one that's clearly another. */
export function coloursOf(pixels: Uint8ClampedArray): Chosen {
  const groups = Array.from({ length: GROUPS }, () => ({ weight: 0, sum: [0, 0, 0] as Lab }));
  let seen = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    seen++;
    const lab = toLab(toHex([pixels[i], pixels[i + 1], pixels[i + 2]]));
    const strong = Math.hypot(lab[1], lab[2]);
    // Greys have no hue, and neither has what's nearly black.
    if (strong < 0.035 || lab[0] < 0.18) continue;
    const g = groups[Math.floor(((Math.atan2(lab[2], lab[1]) / (2 * Math.PI) + 1) % 1) * GROUPS)];
    g.weight += strong;
    lab.forEach((v, k) => (g.sum[k] += v * strong));
  }
  const best = groups.map((g, at) => ({ at, weight: g.weight, colour: g.sum.map((v) => v / (g.weight || 1)) as Lab })).sort((a, b) => b.weight - a.weight);
  // A black and white cover gives a black and white app.
  if (best[0].weight < seen * 0.004) return { accent: "#ececee", second: "#8b8b92", background: "#0e0e10" };
  const [L, a, b] = best[0].colour;
  const strong = Math.hypot(a, b);
  // Bright and strong enough to show what's on, even from a dull cover.
  const more = Math.min(0.2, Math.max(0.11, strong)) / strong;
  const apart = (at: number) => Math.min(Math.abs(at - best[0].at), GROUPS - Math.abs(at - best[0].at));
  const other = best.find((g) => apart(g.at) >= 3 && g.weight > best[0].weight * 0.12);
  return {
    accent: fromLab([Math.min(0.86, Math.max(0.72, L)), a * more, b * more]),
    background: fromLab([0.16, (a / strong) * 0.018, (b / strong) * 0.018]),
    ...(other && { second: atLight(fromLab(other.colour), Math.min(0.7, Math.max(0.52, other.colour[0]))) }),
  };
}

let shown: string | null | undefined;

async function follow() {
  if (!coverOn()) return void (shown = undefined);
  const { player, other } = getState();
  const path = (player?.listening ? other?.cover : player?.track?.cover) ?? null;
  // Without a cover the last song's colours stay.
  if (!path || path === shown) return;
  shown = path;
  const img = (await loadImage(smallCoverUrl(path, 120))) ?? (await loadImage(coverUrl(path)));
  if (!img || shown !== path) return;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIDE;
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(img, 0, 0, SIDE, SIDE);
  setCoverColours(coloursOf(g.getImageData(0, 0, SIDE, SIDE).data));
}

/** Changes the colours with the song while the Cover theme is on. */
export function followCover() {
  subscribe(() => void follow());
  onColours(() => void follow());
}
