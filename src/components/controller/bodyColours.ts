// What each DualSense edition looks like, keyed by the colour code in its
// factory serial (see crates/dualsense/src/colour.rs). Wing is the part
// that's white on the standard controller (the wings and touchpad), core
// is the middle round the sticks, buttons the face buttons and D-pad, and
// back the underside where it differs from the wings.
// Special editions are printed with artwork, so they get a close base
// colour only.

export type BodyColour = { name: string; wing: string; core: string; buttons: string; back?: string };

const BLACK_CORE = "#17161b";

export const BODY_COLOURS: Record<string, BodyColour> = {
  "00": { name: "White", wing: "#ece9ef", core: BLACK_CORE, buttons: "#ece9ef" },
  "01": { name: "Midnight Black", wing: "#2a2a30", core: "#151519", buttons: "#3a3a42" },
  "02": { name: "Cosmic Red", wing: "#8a1a24", core: BLACK_CORE, buttons: "#2c2b31", back: "#1d1c21" },
  "03": { name: "Nova Pink", wing: "#ec9fc0", core: BLACK_CORE, buttons: "#f3c9da" },
  "04": { name: "Galactic Purple", wing: "#5b3f92", core: BLACK_CORE, buttons: "#8a76b8" },
  "05": { name: "Starlight Blue", wing: "#93bfe8", core: BLACK_CORE, buttons: "#cadff4" },
  "06": { name: "Grey Camouflage", wing: "#8e9196", core: "#2d2f33", buttons: "#b4b6ba" },
  "07": { name: "Volcanic Red", wing: "#a3141f", core: BLACK_CORE, buttons: "#2c2b31" },
  "08": { name: "Sterling Silver", wing: "#c3c6cc", core: "#3a3c42", buttons: "#d8dadf" },
  "09": { name: "Cobalt Blue", wing: "#21409a", core: BLACK_CORE, buttons: "#4a64b5" },
  "10": { name: "Chroma Teal", wing: "#36a19f", core: "#16302f", buttons: "#7cc6c3" },
  "11": { name: "Chroma Indigo", wing: "#3d4291", core: "#17183a", buttons: "#7377b8" },
  "12": { name: "Chroma Pearl", wing: "#ebe4ee", core: "#c9c2d0", buttons: "#f2edf4" },
  "30": { name: "30th Anniversary", wing: "#b9b7b3", core: "#5d5f66", buttons: "#cfcdc9" },
  Z1: { name: "God of War Ragnarök", wing: "#a9bdcc", core: "#1d2633", buttons: "#cdd9e2" },
  Z2: { name: "Spider-Man 2", wing: "#b3161f", core: BLACK_CORE, buttons: "#2c2b31", back: "#1d1c21" },
  Z3: { name: "Astro Bot", wing: "#ece9ef", core: "#2a5fcf", buttons: "#ece9ef" },
  Z4: { name: "Fortnite", wing: "#5671d6", core: "#2b2763", buttons: "#9aa9ea" },
  Z6: { name: "The Last of Us", wing: "#57574d", core: BLACK_CORE, buttons: "#7c7c71" },
  ZB: { name: "Icon Blue", wing: "#2e66d6", core: BLACK_CORE, buttons: "#7ea1e6" },
  ZE: { name: "Genshin Impact", wing: "#efe8d6", core: "#33477a", buttons: "#f5f0e3" },
};

const KEY = "palmsong.bodyColour";

/** The colour code to show: what the plugged-in controller says, or the
 * last one it said (so the model still matches while it's unplugged). */
export function bodyColourCode(reported: string | null | undefined): string | null {
  try {
    if (reported) {
      localStorage.setItem(KEY, reported);
      return reported;
    }
    return localStorage.getItem(KEY);
  } catch {
    return reported ?? null;
  }
}
