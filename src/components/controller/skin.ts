// The controller's skin: how high the shell is at every point, seen from the front and from the
// back, as two maps over x and z in millimetres. Stickers lie on it and the pointer finds its spot
// on it, instead of searching the model's 112,000 triangles.
import * as THREE from "three";
import type { Side } from "../../lib/looks";

/** The maps' extent on the model, x and z, with a cell every millimetre. */
export const AREA = { x: -86, z: -62, w: 172, h: 130 } as const;
const W = AREA.w;
const H = AREA.h;

/** One side, as arrays of W x H cells. */
type Map = {
  /** The shell's height, smooth across the holes the buttons sit in. */
  height: Float32Array;
  /** Where the middle of a sticker may be: on the shell, not on a button, stick or the touchpad. */
  free: Uint8Array;
};

export type Skin = Record<Side, Map>;

/** What a mesh is to the skin: the front or back shell, the touchpad in the front one, or the
 *  controls that stick out of them. */
export type SkinPart = { geometry: THREE.BufferGeometry; is: "front" | "back" | "control"; pad?: number };

/** Which way out of the shell is. */
export const outwards = (side: Side) => (side === "front" ? 1 : -1);

/** Calls `put(cell, y)` for each cell under each triangle. */
function cover(g: THREE.BufferGeometry, put: (cell: number, y: number, vertex: number) => void) {
  const p = g.attributes.position;
  const idx = g.index;
  const n = idx ? idx.count : p.count;
  const at = (i: number) => (idx ? idx.getX(i) : i);
  for (let t = 0; t < n; t += 3) {
    const a = at(t), b = at(t + 1), c = at(t + 2);
    const ax = p.getX(a) - AREA.x, az = p.getZ(a) - AREA.z;
    const bx = p.getX(b) - AREA.x, bz = p.getZ(b) - AREA.z;
    const cx = p.getX(c) - AREA.x, cz = p.getZ(c) - AREA.z;
    const area = (bx - ax) * (cz - az) - (cx - ax) * (bz - az);
    if (Math.abs(area) < 1e-9) continue;
    const ay = p.getY(a), by = p.getY(b), cy = p.getY(c);
    const x1 = Math.min(W - 1, Math.floor(Math.max(ax, bx, cx))), z1 = Math.min(H - 1, Math.floor(Math.max(az, bz, cz)));
    for (let z = Math.max(0, Math.ceil(Math.min(az, bz, cz))); z <= z1; z++)
      for (let x = Math.max(0, Math.ceil(Math.min(ax, bx, cx))); x <= x1; x++) {
        const v = ((x - ax) * (cz - az) - (cx - ax) * (z - az)) / area;
        const w = ((bx - ax) * (z - az) - (x - ax) * (bz - az)) / area;
        if (v < -1e-4 || w < -1e-4 || v + w > 1.0001) continue;
        put(z * W + x, ay + v * (by - ay) + w * (cy - ay), a);
      }
  }
}

/** Gives every unknown cell a height that carries on smoothly from the known ones round it. */
function fill(height: Float32Array, known: Uint8Array) {
  const holes: number[] = [];
  const seen = known.slice();
  let edge: number[] = [];
  const around = (i: number) => {
    const x = i % W;
    return [x > 0 ? i - 1 : -1, x < W - 1 ? i + 1 : -1, i - W, i + W].filter((j) => j >= 0 && j < W * H);
  };
  for (let i = 0; i < W * H; i++) if (!known[i] && around(i).some((j) => known[j])) edge.push(i);
  while (edge.length) {
    const next: number[] = [];
    const values = edge.map((i) => {
      const from = around(i).filter((j) => seen[j]);
      return from.reduce((sum, j) => sum + height[j], 0) / from.length;
    });
    edge.forEach((i, k) => {
      height[i] = values[k];
      seen[i] = 1;
      holes.push(i);
    });
    for (const i of edge) for (const j of around(i)) if (seen[j] === 0) (seen[j] = 2), next.push(j);
    for (const j of next) seen[j] = 0;
    edge = next;
  }
  for (let pass = 0; pass < 60; pass++)
    for (const i of holes) {
      const x = i % W;
      if (x === 0 || x === W - 1 || i < W || i >= W * (H - 1)) continue;
      height[i] = (height[i - 1] + height[i + 1] + height[i - W] + height[i + W]) / 4;
    }
}

/** How steep the shell may be under a sticker's middle: less than this and it faces sideways. */
const STEEPEST = 0.4;

export function makeSkin(parts: SkinPart[]): Skin {
  const one = (side: Side): Map => {
    const out = outwards(side);
    const height = new Float32Array(W * H).fill(-1e9);
    const control = new Float32Array(W * H).fill(-1e9);
    const pad = new Uint8Array(W * H);
    for (const part of parts) {
      const part_ = part.geometry.attributes.aPart;
      if (part.is === side)
        cover(part.geometry, (i, y, v) => {
          if (y * out <= height[i]) return;
          height[i] = y * out;
          pad[i] = part.pad !== undefined && part_?.getX(v) === part.pad ? 1 : 0;
        });
      else if (part.is === "control") cover(part.geometry, (i, y) => (control[i] = Math.max(control[i], y * out)));
    }
    const known = new Uint8Array(W * H);
    const free = new Uint8Array(W * H);
    for (let z = 1; z < H - 1; z++)
      for (let x = 1; x < W - 1; x++) {
        const i = z * W + x;
        let under = false;
        for (const j of [i, i - 1, i + 1, i - W, i + W]) if (control[j] > height[i] - 1) under = true;
        // The wells round the sticks are shell too, deep below the rest of it.
        const deep = [i - 4, i + 4, i - 4 * W, i + 4 * W].some((j) => height[j] - height[i] > 5);
        known[i] = height[i] > -1e8 && !under && !deep ? 1 : 0;
        free[i] = known[i] && !pad[i] ? 1 : 0;
      }
    fill(height, known);
    for (let i = 0; i < W * H; i++) height[i] *= out;
    const map = { height, free };
    for (let z = 0; z < H; z++)
      for (let x = 0; x < W; x++) {
        const i = z * W + x;
        if (free[i] && Math.abs(normalAt(map, side, x + AREA.x, z + AREA.z).y) < STEEPEST) free[i] = 0;
      }
    return map;
  };
  return { front: one("front"), back: one("back") };
}

const within = (v: number, hi: number) => Math.min(hi, Math.max(0, v));

/** The shell's height at x, z. */
export function heightAt(m: Map, x: number, z: number): number {
  const fx = within(x - AREA.x, W - 1.001);
  const fz = within(z - AREA.z, H - 1.001);
  const i = Math.floor(fz) * W + Math.floor(fx);
  const u = fx % 1;
  const v = fz % 1;
  const a = m.height;
  return (a[i] * (1 - u) + a[i + 1] * u) * (1 - v) + (a[i + W] * (1 - u) + a[i + W + 1] * u) * v;
}

/** The way out of the shell at x, z, evened out over a few millimetres. */
export function normalAt(m: Map, side: Side, x: number, z: number): THREE.Vector3 {
  const d = 3;
  const dx = (heightAt(m, x + d, z) - heightAt(m, x - d, z)) / (2 * d);
  const dz = (heightAt(m, x, z + d) - heightAt(m, x, z - d)) / (2 * d);
  return new THREE.Vector3(-dx, 1, -dz).normalize().multiplyScalar(outwards(side));
}

/** The free spot nearest to x, z: a sticker dragged onto a button stays beside it. */
export function nearestFree(m: Map, x: number, z: number): { x: number; z: number } {
  const cx = Math.round(within(x - AREA.x, W - 1));
  const cz = Math.round(within(z - AREA.z, H - 1));
  if (m.free[cz * W + cx] && Math.abs(x - AREA.x - cx) <= 0.5 && Math.abs(z - AREA.z - cz) <= 0.5) return { x, z };
  let best = Infinity;
  let found = { x, z };
  for (let r = 0; r < W; r++) {
    // Nothing in a wider ring is closer.
    if (r * r > best) break;
    for (let j = -r; j <= r; j++)
      for (let i = -r; i <= r; i += Math.abs(j) === r ? 1 : 2 * r || 1) {
        const px = cx + i;
        const pz = cz + j;
        if (px < 0 || pz < 0 || px >= W || pz >= H || !m.free[pz * W + px]) continue;
        const d = (px + AREA.x - x) ** 2 + (pz + AREA.z - z) ** 2;
        if (d < best) {
          best = d;
          found = { x: px + AREA.x, z: pz + AREA.z };
        }
      }
  }
  return found;
}

/** Where a ray comes onto this side of the shell from outside, or null. */
export function cast(m: Map, side: Side, ray: THREE.Ray): THREE.Vector3 | null {
  const out = outwards(side);
  const { origin: o, direction: d } = ray;
  // Only the part of it near the controller.
  const mid = -o.dot(d);
  const p = new THREE.Vector3();
  const above = (t: number) => {
    ray.at(t, p);
    return (p.y - heightAt(m, p.x, p.z)) * out;
  };
  let was = above(mid - 140);
  for (let t = mid - 139; t < mid + 140; t++) {
    const now = above(t);
    if (was > 0 && now <= 0) {
      let a = t - 1;
      let b = t;
      for (let k = 0; k < 10; k++) {
        const c = (a + b) / 2;
        if (above(c) > 0) a = c;
        else b = c;
      }
      ray.at(b, p);
      const onIt = p.x > AREA.x && p.x < AREA.x + W - 1 && p.z > AREA.z && p.z < AREA.z + H - 1;
      return onIt ? p.clone() : null;
    }
    was = now;
  }
  return null;
}

/** Both heights, front in red and back in green, for the shader. */
export function skinTexture(s: Skin): THREE.DataTexture {
  const data = new Uint16Array(W * H * 2);
  for (let i = 0; i < W * H; i++) {
    data[i * 2] = THREE.DataUtils.toHalfFloat(s.front.height[i]);
    data[i * 2 + 1] = THREE.DataUtils.toHalfFloat(s.back.height[i]);
  }
  const t = new THREE.DataTexture(data, W, H, THREE.RGFormat, THREE.HalfFloatType);
  t.minFilter = t.magFilter = THREE.LinearFilter;
  t.needsUpdate = true;
  return t;
}
