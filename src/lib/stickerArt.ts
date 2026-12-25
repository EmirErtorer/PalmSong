// The pictures on stickers: the ready-made ones, drawn for this app, and people's own. Each is
// drawn once at one size, cut to its shape, with its white border.
import lounge from "../art/yuzsuz/lounge.webp";
import peek from "../art/yuzsuz/peek.webp";
import pose from "../art/yuzsuz/pose.webp";
import rest from "../art/yuzsuz/rest.webp";
import sit from "../art/yuzsuz/sit.webp";
import { coverUrl } from "./api";
import { pictureFile, type Sticker } from "./looks";
import { loadImage } from "./shareCard";
import { tx } from "../i18n";

const INK = "#16070b";
const PINK = "#ff3d7f";
const BLOOD = "#c0122a";
const CREAM = "#f4ecea";
const MINT = "#3dffbd";
const AMBER = "#ffb547";
const SKY = "#7cc8ff";
const VIOLET = "#7a63ff";

/** On a 100 x 100 field. */
const MADE: Record<string, { name: string; svg: string }> = {
  heart: { name: tx("Heart"), svg: `<path fill="${PINK}" d="M50 90C18 66 6 50 6 32A23 23 0 0 1 50 23a23 23 0 0 1 44 9c0 18-12 34-44 58Z"/><path fill="none" stroke="${CREAM}" stroke-width="6" stroke-linecap="round" d="M20 33a12 12 0 0 1 10-12"/>` },
  star: { name: tx("Star"), svg: `<path fill="${AMBER}" stroke="${AMBER}" stroke-width="8" stroke-linejoin="round" d="m50 10 12 26 28 4-20 20 5 28-25-14-25 14 5-28-20-20 28-4Z"/>` },
  bolt: { name: tx("Bolt"), svg: `<path fill="${MINT}" stroke="${MINT}" stroke-width="6" stroke-linejoin="round" d="M58 8 20 56h24l-6 36 42-52H54Z"/>` },
  moon: { name: tx("Moon"), svg: `<path fill="${CREAM}" d="M64 8a42 42 0 1 0 28 60A36 36 0 0 1 64 8Z"/><circle cx="34" cy="48" r="5" fill="#d9c9c6"/><circle cx="46" cy="70" r="7" fill="#d9c9c6"/>` },
  note: { name: tx("Note"), svg: `<path fill="none" stroke="${VIOLET}" stroke-width="9" stroke-linejoin="round" d="M36 76V22l44-10v54"/><path fill="${VIOLET}" d="m36 22 44-10v15L36 37Z"/><ellipse cx="24" cy="77" rx="16" ry="12" fill="${VIOLET}"/><ellipse cx="68" cy="67" rx="16" ry="12" fill="${VIOLET}"/>` },
  wave: { name: tx("Sound wave"), svg: `<g fill="none" stroke="${PINK}" stroke-width="10" stroke-linecap="round"><path d="M10 42v16M26 28v44M42 10v80M58 24v52M74 34v32M90 44v12"/></g>` },
  palm: { name: tx("Palm"), svg: `<circle cx="50" cy="50" r="46" fill="${AMBER}"/><path fill="${BLOOD}" d="M4 62a46 46 0 0 0 92 0Z"/><path fill="${INK}" d="M47 92c4-16 4-32 1-46l6-1c5 15 5 31 3 47Z"/><g fill="${INK}"><path d="M51 46C38 30 24 32 16 44c12-5 24-4 35 2Z"/><path d="M51 46C42 26 30 18 18 22c14 3 24 12 33 24Z"/><path d="M51 46c2-18 14-28 28-26-12 4-21 13-28 26Z"/><path d="M51 46c13-12 28-9 34 4-11-6-22-7-34-4Z"/></g>` },
  flower: { name: tx("Flower"), svg: `<g fill="${SKY}"><circle cx="50" cy="24" r="18"/><circle cx="75" cy="42" r="18"/><circle cx="65" cy="71" r="18"/><circle cx="35" cy="71" r="18"/><circle cx="25" cy="42" r="18"/></g><circle cx="50" cy="51" r="14" fill="${AMBER}"/>` },
  smile: { name: tx("Smile"), svg: `<circle cx="50" cy="50" r="45" fill="${AMBER}"/><ellipse cx="35" cy="40" rx="6" ry="9" fill="${INK}"/><ellipse cx="65" cy="40" rx="6" ry="9" fill="${INK}"/><path fill="none" stroke="${INK}" stroke-width="7" stroke-linecap="round" d="M26 60c10 18 38 18 48 0"/>` },
  record: { name: tx("Record"), svg: `<circle cx="50" cy="50" r="46" fill="${INK}"/><g fill="none" stroke="#4a3539" stroke-width="2"><circle cx="50" cy="50" r="38"/><circle cx="50" cy="50" r="31"/><circle cx="50" cy="50" r="24"/></g><circle cx="50" cy="50" r="17" fill="${PINK}"/><circle cx="50" cy="50" r="4" fill="${CREAM}"/>` },
  cherries: { name: tx("Cherries"), svg: `<path fill="none" stroke="#2f8f5b" stroke-width="6" stroke-linecap="round" d="M30 62C34 38 48 20 70 12c-2 22 0 38 4 52"/><path fill="#2f8f5b" d="M70 12c-14-8-28-4-34 8 14 4 26 2 34-8Z"/><circle cx="28" cy="72" r="19" fill="${BLOOD}"/><circle cx="73" cy="74" r="19" fill="${BLOOD}"/><g fill="none" stroke="${CREAM}" stroke-width="4" stroke-linecap="round"><path d="M18 70a10 10 0 0 1 7-9M63 72a10 10 0 0 1 7-9"/></g>` },
  ghost: { name: tx("Ghost"), svg: `<path fill="${CREAM}" d="M50 6c-22 0-36 16-36 38v46l12-9 12 9 12-9 12 9 12-9 12 9V44C86 22 72 6 50 6Z"/><ellipse cx="38" cy="44" rx="6" ry="8" fill="${INK}"/><ellipse cx="62" cy="44" rx="6" ry="8" fill="${INK}"/><ellipse cx="50" cy="62" rx="6" ry="5" fill="${PINK}"/>` },
};
const PREFIX = "made:";
export const READY_MADE = Object.keys(MADE).map((k) => PREFIX + k);

/** Yüzsüz, a real cat, in photos. `wide`: width by height. */
const YUZSUZ: Record<string, { name: string; url: string; wide: number }> = {
  "yuzsuz-peek": { name: tx("Yüzsüz peeking"), url: peek, wide: 503 / 512 },
  "yuzsuz-sit": { name: tx("Yüzsüz sitting"), url: sit, wide: 372 / 512 },
  "yuzsuz-lounge": { name: tx("Yüzsüz lounging"), url: lounge, wide: 512 / 389 },
  "yuzsuz-pose": { name: tx("Yüzsüz posing"), url: pose, wide: 288 / 512 },
  "yuzsuz-rest": { name: tx("Yüzsüz resting"), url: rest, wide: 506 / 512 },
};
export const YUZSUZ_ART = Object.entries(YUZSUZ).map(([k, { wide }]) => ({ art: PREFIX + k, wide }));

const madeArt = (art: string) => (art.startsWith(PREFIX) ? art.slice(PREFIX.length) : "");
export const isReadyMade = (art: string) => art.startsWith(PREFIX);
export const isYuzsuz = (art: string) => madeArt(art) in YUZSUZ;

export const artName = (art: string) => (MADE[madeArt(art)] ?? YUZSUZ[madeArt(art)])?.name ?? tx("Your picture");

/** Where the picture can be shown from. */
export function artUrl(art: string): string {
  if (isYuzsuz(art)) return YUZSUZ[madeArt(art)].url;
  const made = MADE[madeArt(art)];
  if (!made) return coverUrl(pictureFile(art))!;
  return `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="400" height="400" viewBox="0 0 100 100">${made.svg}</svg>`)}`;
}

/** Side of a drawn sticker (px). */
export const ART = 512;
/** Cells across its see-through map. */
const ALPHA = 64;

export interface Art {
  canvas: HTMLCanvasElement;
  /** How much of the square it fills, across and down (0..1). */
  w: number;
  h: number;
  /** Whether a spot on it (0..1 across and down) shows something. */
  solid: (u: number, v: number) => boolean;
}

/** Stickers that look the same share their picture. */
export const artKey = (s: Pick<Sticker, "art" | "cut" | "border">) => `${s.art}|${s.cut}|${s.border}`;

function canvasOf(side: number) {
  const c = document.createElement("canvas");
  c.width = c.height = side;
  return c;
}

/** Draws a sticker, or null when its picture can't be read any more. */
export async function drawArt({ art, cut, border }: Pick<Sticker, "art" | "cut" | "border">): Promise<Art | null> {
  const img = await loadImage(artUrl(art));
  if (!img || !img.naturalWidth) return null;
  const iw = img.naturalWidth;
  const ih = img.naturalHeight;
  // Room for the border, and an empty pixel at the edges so nothing smears past them.
  const edge = border ? ART * 0.045 : 0;
  const room = ART - 2 * edge - 4;
  const k = cut === "circle" ? room / Math.min(iw, ih) : room / Math.max(iw, ih);
  const w = cut === "circle" ? room : iw * k;
  const h = cut === "circle" ? room : ih * k;
  const c = canvasOf(ART);
  const g = c.getContext("2d")!;
  g.imageSmoothingQuality = "high";
  const outline = (grow: number) => {
    const rw = w + 2 * grow;
    const rh = h + 2 * grow;
    const r = cut === "circle" ? rw / 2 : Math.min(w, h) * 0.16 + grow;
    g.beginPath();
    g.roundRect((ART - rw) / 2, (ART - rh) / 2, rw, rh, r);
  };
  const picture = (to: CanvasRenderingContext2D) => to.drawImage(img, (ART - iw * k) / 2, (ART - ih * k) / 2, iw * k, ih * k);
  if (cut === "cut") {
    if (border) {
      // The picture in white, pushed out all the way round it.
      const white = canvasOf(ART);
      const wg = white.getContext("2d")!;
      picture(wg);
      wg.globalCompositeOperation = "source-in";
      wg.fillStyle = "#ffffff";
      wg.fillRect(0, 0, ART, ART);
      for (let i = 0; i < 32; i++) g.drawImage(white, Math.cos((i * Math.PI) / 16) * edge, Math.sin((i * Math.PI) / 16) * edge);
    }
    picture(g);
  } else {
    if (border) {
      outline(edge);
      g.fillStyle = "#ffffff";
      g.fill();
    }
    g.save();
    outline(0);
    g.clip();
    picture(g);
    g.restore();
  }
  const small = canvasOf(ALPHA).getContext("2d", { willReadFrequently: true })!;
  small.drawImage(c, 0, 0, ALPHA, ALPHA);
  const { data } = small.getImageData(0, 0, ALPHA, ALPHA);
  const cell = (v: number) => Math.min(ALPHA - 1, Math.floor(v * ALPHA));
  return {
    canvas: c,
    w: (w + 2 * edge) / ART,
    h: (h + 2 * edge) / ART,
    solid: (u, v) => u >= 0 && v >= 0 && u < 1 && v < 1 && data[(cell(v) * ALPHA + cell(u)) * 4 + 3] > 40,
  };
}

/** A picture's longest side in a sticker file (px). */
const LONGEST = 512;

/** Makes a sticker file from a picture: empty edges cut off, and no bigger than it's ever shown. */
export async function trimPicture(picture: Blob): Promise<Uint8Array> {
  const url = URL.createObjectURL(picture);
  try {
    const img = await loadImage(url);
    if (!img || !img.naturalWidth) throw new Error(tx("That picture can't be read. Try it as a PNG or JPEG."));
    // A first pass small enough for any computer, big enough to cut the edges off and still be sharp.
    const k = Math.min(1, (2 * LONGEST) / Math.max(img.naturalWidth, img.naturalHeight));
    const w = Math.max(1, Math.round(img.naturalWidth * k));
    const h = Math.max(1, Math.round(img.naturalHeight * k));
    const c = document.createElement("canvas");
    [c.width, c.height] = [w, h];
    const g = c.getContext("2d", { willReadFrequently: true })!;
    g.imageSmoothingQuality = "high";
    g.drawImage(img, 0, 0, w, h);
    const { data } = g.getImageData(0, 0, w, h);
    let [x0, y0, x1, y1] = [w, h, -1, -1];
    for (let y = 0; y < h; y++)
      for (let x = 0; x < w; x++)
        if (data[(y * w + x) * 4 + 3] > 8) {
          x0 = Math.min(x0, x);
          x1 = Math.max(x1, x);
          y0 = Math.min(y0, y);
          y1 = y;
        }
    if (x1 < 0) throw new Error(tx("That picture is empty: all of it is see-through."));
    const cw = x1 - x0 + 1;
    const ch = y1 - y0 + 1;
    const f = Math.min(1, LONGEST / Math.max(cw, ch));
    const out = document.createElement("canvas");
    [out.width, out.height] = [Math.max(1, Math.round(cw * f)), Math.max(1, Math.round(ch * f))];
    const o = out.getContext("2d")!;
    o.imageSmoothingQuality = "high";
    o.drawImage(c, x0, y0, cw, ch, 0, 0, out.width, out.height);
    const png = await new Promise<Blob | null>((done) => out.toBlob(done, "image/png"));
    if (!png) throw new Error(tx("That picture couldn't be made into a sticker."));
    return new Uint8Array(await png.arrayBuffer());
  } finally {
    URL.revokeObjectURL(url);
  }
}
