// What each DualSense looks like, by the colour code in its serial (see
// crates/dualsense/src/colour.rs), and the colours to choose from. Printed special editions get a
// close base colour, and no name or choice of their own.
import type { Look, Paint } from "../../lib/looks";
import { tx, txc } from "../../i18n";

const BLACK_CORE = "#17161b";

/** Shell, the middle round the sticks, face buttons and D-pad, and the underside where it differs. */
const paint = (shell: string, centre: string, buttons: string, back = shell): Paint => ({ shell, centre, buttons, back });

/** The model's own look, which needs no tint. */
const WHITE = "00";

const PAINTS: Record<string, Paint> = {
  [WHITE]: paint("#ece9ef", BLACK_CORE, "#ece9ef"),
  "01": paint("#2a2a30", "#151519", "#3a3a42"),
  "02": paint("#8a1a24", BLACK_CORE, "#2c2b31", "#1d1c21"),
  "03": paint("#ec9fc0", BLACK_CORE, "#f3c9da"),
  "04": paint("#5b3f92", BLACK_CORE, "#8a76b8"),
  "05": paint("#93bfe8", BLACK_CORE, "#cadff4"),
  "06": paint("#8e9196", "#2d2f33", "#b4b6ba"),
  "07": paint("#a3141f", BLACK_CORE, "#2c2b31"),
  "08": paint("#c3c6cc", "#3a3c42", "#d8dadf"),
  "09": paint("#21409a", BLACK_CORE, "#4a64b5"),
  "10": paint("#36a19f", "#16302f", "#7cc6c3"),
  "11": paint("#3d4291", "#17183a", "#7377b8"),
  "12": paint("#ebe4ee", "#c9c2d0", "#f2edf4"),
  "30": paint("#b9b7b3", "#5d5f66", "#cfcdc9"),
  Z1: paint("#a9bdcc", "#1d2633", "#cdd9e2"),
  Z2: paint("#b3161f", BLACK_CORE, "#2c2b31", "#1d1c21"),
  Z3: paint("#ece9ef", "#2a5fcf", "#ece9ef"),
  Z4: paint("#5671d6", "#2b2763", "#9aa9ea"),
  Z6: paint("#57574d", BLACK_CORE, "#7c7c71"),
  ZB: paint("#2e66d6", BLACK_CORE, "#7ea1e6"),
  ZE: paint("#efe8d6", "#33477a", "#f5f0e3"),
  palmsong: paint("#2a1418", "#120c0d", "#ff3d7f", "#c0122a"),
};

/** The colours to choose from, under PalmSong's own names. */
export const READY_PAINTS: { id: string; name: string }[] = [
  { id: WHITE, name: tx("Snow") },
  { id: "12", name: txc("body colour", "Shell") },
  { id: "08", name: tx("Moonlight") },
  { id: "30", name: tx("Pebble") },
  { id: "06", name: tx("Smoke") },
  { id: "01", name: tx("Ink") },
  { id: "palmsong", name: "PalmSong" },
  { id: "02", name: tx("Cherry") },
  { id: "07", name: tx("Ember") },
  { id: "03", name: tx("Blossom") },
  { id: "04", name: tx("Plum") },
  { id: "11", name: tx("Dusk") },
  { id: "09", name: tx("Deep sea") },
  { id: "ZB", name: tx("Lagoon") },
  { id: "05", name: tx("Sky") },
  { id: "10", name: tx("Palm") },
];

export const paintById = (id: string): Paint => PAINTS[id] ?? PAINTS[WHITE];

const KEY = "palmsong.bodyColour";

/** The colour code of the plugged-in controller, or of the last one (so the model still matches
 *  while it's unplugged). */
export function bodyColourCode(reported: string | null | undefined): string | null {
  try {
    if (reported) {
      if (localStorage.getItem(KEY) !== reported) localStorage.setItem(KEY, reported);
      return reported;
    }
    return localStorage.getItem(KEY);
  } catch {
    return reported ?? null;
  }
}

/** A look's colours. `own`: the model's own white look is all it takes. */
export function paintOf(colour: Look["colour"], reported: string | null | undefined): { paint: Paint; own: boolean } {
  if (typeof colour !== "string") return { paint: colour, own: false };
  const id = colour === "match" ? (bodyColourCode(reported) ?? WHITE) : colour;
  return { paint: paintById(id), own: !(id in PAINTS) || id === WHITE };
}
