// The light bar's colour, worked out the way the real one's is (crates/engine/src/lights.rs).
import * as THREE from "three";
import type { Settings } from "../../lib/types";

const tmp = new THREE.Color();

/** Sets `to` to the light's colour and returns how bright it is (0..1). `energy`: how much is going
 *  on in the music, null while nothing plays. */
export function lightOf(l: Settings["lights"], energy: number | null, to: THREE.Color): number {
  if (l.mode === "off") {
    to.setRGB(0, 0, 0);
    return 0;
  }
  if (l.mode === "static") {
    const [r, g, b] = l.color;
    to.setRGB(r / 255, g / 255, b / 255, THREE.SRGBColorSpace);
    return l.brightness * (energy == null ? 0.7 : 0.6 + 0.4 * energy);
  }
  // Calm is deep blue, then violet, and hot red at the peak.
  const hue = energy == null ? 0.7 : 0.66 - 0.66 * energy ** 0.8;
  to.copy(hsv(hue, energy == null ? 0.8 : 0.95));
  return l.brightness * (energy == null ? 0.5 : 0.4 + 0.6 * energy);
}

function hsv(h: number, s: number): THREE.Color {
  const part = (n: number) => {
    const k = (n + h * 6) % 6;
    return 1 - s * Math.max(0, Math.min(k, 4 - k, 1));
  };
  return tmp.setRGB(part(5), part(3), part(1), THREE.SRGBColorSpace);
}
