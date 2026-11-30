// The controller's body as a signed distance field, in millimetres, and the
// mesher that turns it into triangles. Axes match the DualSense's motion
// sensors and three.js: x to the right, y up out of the face, z towards the
// player (the grips point at +z, the triggers at -z).
//
// The body is the photo-traced outline inflated into a rounded solid, which
// keeps the silhouette exact while every edge stays soft like the moulding.

export type Sdf = (x: number, y: number, z: number) => number;

const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));

/** Where things sit on the face (x, z), measured from a top-down photo of
 * a DualSense scaled to its 160 mm width. Shared by the body, the parts and
 * the shader that paints the shell and the vibrations. */
export const LAYOUT = {
  dpad: [-56, -23] as const,
  face: [56, -23] as const,
  faceSpacing: 13.1,
  stickL: [-31.5, 2.5] as const,
  stickR: [31.5, 2.5] as const,
  ps: [0, 4] as const,
  mute: [0, 14.5] as const,
  create: [-41.5, -41.5] as const,
  options: [41.5, -41.5] as const,
  /** The haptic actuators, inside the grips. */
  actuatorL: [-57, 24] as const,
  actuatorR: [57, 24] as const,
};

/** The body's outline seen from above (right half, x >= 0, from the middle
 * of the back edge round to the middle of the notch), traced from a
 * top-down photo of a DualSense. */
const OUTLINE_RIGHT: [number, number][] = [
  [0, -50.5], [20, -50.5], [40, -50], [58, -49.5], [68, -47], [75, -41], [79, -31], [80.5, -18],
  [80.5, -4], [79.5, 12], [77.5, 28], [75, 42], [71.5, 53], [65.5, 59], [58, 60], [51, 57.5],
  [46.5, 51], [43.5, 42], [40.5, 33], [35, 26.5], [24, 22.8], [12, 21.8], [0, 21.6],
];

/** Closed Catmull-Rom curve through the outline, as a polyline. */
function outlinePolyline(): [number, number][] {
  const right = OUTLINE_RIGHT;
  const left = right.slice(1, -1).reverse().map(([x, z]) => [-x, z] as [number, number]);
  const pts = [...right, ...left];
  const n = pts.length;
  const out: [number, number][] = [];
  for (let i = 0; i < n; i++) {
    const p0 = pts[(i - 1 + n) % n], p1 = pts[i], p2 = pts[(i + 1) % n], p3 = pts[(i + 2) % n];
    for (let k = 0; k < 10; k++) {
      const t = k / 10, t2 = t * t, t3 = t2 * t;
      const f = (a: number, b: number, c: number, d: number) =>
        0.5 * (2 * b + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3);
      out.push([f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1])]);
    }
  }
  return out;
}

/** Signed distance to the outline (negative inside), sampled on a 0.5 mm
 * grid once and read back bilinearly: exact distance to a few hundred
 * segments per lookup would be too slow for meshing. */
const GRID = { x0: -92, z0: -64, step: 0.5, nx: 369, nz: 273 };
let outlineGrid: Float32Array | null = null;
function outlineDistanceGrid(): Float32Array {
  if (outlineGrid) return outlineGrid;
  const poly = outlinePolyline();
  const g = new Float32Array(GRID.nx * GRID.nz);
  const n = poly.length;
  for (let j = 0; j < GRID.nz; j++) {
    const pz = GRID.z0 + j * GRID.step;
    for (let i = 0; i < GRID.nx; i++) {
      const px = GRID.x0 + i * GRID.step;
      let best = Infinity;
      let inside = false;
      for (let k = 0, m = n - 1; k < n; m = k++) {
        const [ax, az] = poly[m];
        const [bx, bz] = poly[k];
        const ex = bx - ax, ez = bz - az;
        const t = clamp(((px - ax) * ex + (pz - az) * ez) / (ex * ex + ez * ez || 1), 0, 1);
        const dx = ax + ex * t - px, dz = az + ez * t - pz;
        best = Math.min(best, dx * dx + dz * dz);
        if (az > pz !== bz > pz && px < ax + ((pz - az) * ex) / ez) inside = !inside;
      }
      g[i + j * GRID.nx] = inside ? -Math.sqrt(best) : Math.sqrt(best);
    }
  }
  outlineGrid = g;
  return g;
}

export function outlineDistance(x: number, z: number): number {
  const g = outlineDistanceGrid();
  const fx = (x - GRID.x0) / GRID.step;
  const fz = (z - GRID.z0) / GRID.step;
  const cx = clamp(fx, 0, GRID.nx - 1.001);
  const cz = clamp(fz, 0, GRID.nz - 1.001);
  const i = Math.floor(cx), j = Math.floor(cz);
  const u = cx - i, v = cz - j;
  const at = (a: number, b: number) => g[a + b * GRID.nx];
  const d = (at(i, j) * (1 - u) + at(i + 1, j) * u) * (1 - v) + (at(i, j + 1) * (1 - u) + at(i + 1, j + 1) * u) * v;
  return d + Math.hypot(fx - cx, fz - cz) * GRID.step;
}

const smoothstep = (a: number, b: number, v: number) => {
  const t = clamp((v - a) / (b - a), 0, 1);
  return t * t * (3 - 2 * t);
};

/** How far the face drops below the touchpad's level at (x, z): the wings'
 * outer shoulders round off, and the grips plunge towards the player. */
export function faceDrop(x: number, z: number) {
  const w = smoothstep(20, 44, Math.abs(x));
  const t = Math.max(0, z + 4) / 62;
  return 22 * w * Math.pow(t, 1.6) + 0.0007 * x * x;
}

/** The DualSense body: its top-view outline inflated into a pillowy solid
 * about 30 mm thick with fully rounded edges, the grips bent down and
 * thickened as they come towards the player. 160 mm wide, about 110 mm from
 * the back edge to the grip tips. */
export const body: Sdf = (x, y, z) => {
  const d2 = outlineDistance(x, z);
  if (d2 > 30) return d2;
  const w = smoothstep(20, 44, Math.abs(x));
  const t = Math.max(0, z + 4) / 62;
  // Slope of the bend, so the grips keep their thickness where they drop.
  const slope = (22 * w * 1.6 * Math.pow(t, 0.6)) / 62;
  const h = (15 + 1.5 * w * smoothstep(-5, 30, z)) * Math.sqrt(1 + slope * slope);
  const top = 15 - faceDrop(x, z);
  const yc = top - h;
  const R = Math.min(13.5, h - 0.5);
  const qx = d2 + R;
  const qy = Math.abs(y - yc) - h + R;
  return Math.min(Math.max(qx, qy), 0) + Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) - R;
};

/** Bounds that safely contain the body. */
export const BODY_BOUNDS = { lo: [-84, -54, -56] as const, hi: [84, 20, 66] as const };

export function gradient(f: Sdf, x: number, y: number, z: number, e = 0.2): [number, number, number] {
  const gx = f(x + e, y, z) - f(x - e, y, z);
  const gy = f(x, y + e, z) - f(x, y - e, z);
  const gz = f(x, y, z + e) - f(x, y, z - e);
  const n = Math.hypot(gx, gy, gz) || 1;
  return [gx / n, gy / n, gz / n];
}

/** Height of the surface's top at (x, z), and its normal there, or null
 * where (x, z) is off the body. */
export function topAt(f: Sdf, x: number, z: number): { y: number; n: [number, number, number] } | null {
  let hi = 40;
  let lo = hi;
  for (let y = hi; y > -60; y -= 1) {
    if (f(x, y, z) < 0) {
      lo = y;
      break;
    }
    hi = y;
  }
  if (lo === 40) return null;
  for (let i = 0; i < 22; i++) {
    const m = (hi + lo) / 2;
    if (f(x, m, z) < 0) lo = m;
    else hi = m;
  }
  const y = (hi + lo) / 2;
  return { y, n: gradient(f, x, y, z) };
}

export type MeshData = { positions: Float32Array; normals: Float32Array; indices: Uint32Array };

/** Naive surface nets: one vertex per grid cell the surface passes through,
 * snapped onto the true surface, with normals from the field's gradient so
 * the shading is smooth. */
export function surfaceNets(f: Sdf, lo: readonly number[], hi: readonly number[], h: number): MeshData {
  const nx = Math.ceil((hi[0] - lo[0]) / h) + 1;
  const ny = Math.ceil((hi[1] - lo[1]) / h) + 1;
  const nz = Math.ceil((hi[2] - lo[2]) / h) + 1;
  const val = new Float32Array(nx * ny * nz);
  const at = (i: number, j: number, k: number) => i + nx * (j + ny * k);
  for (let k = 0; k < nz; k++)
    for (let j = 0; j < ny; j++)
      for (let i = 0; i < nx; i++) val[at(i, j, k)] = f(lo[0] + i * h, lo[1] + j * h, lo[2] + k * h);

  const cx = nx - 1, cy = ny - 1;
  const cell = new Int32Array(cx * cy * (nz - 1)).fill(-1);
  const cat = (i: number, j: number, k: number) => i + cx * (j + cy * k);
  const corner = [
    [0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0],
    [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1],
  ];
  const edges = [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
  const pos: number[] = [];
  const v = new Float32Array(8);
  for (let k = 0; k < nz - 1; k++)
    for (let j = 0; j < ny - 1; j++)
      for (let i = 0; i < nx - 1; i++) {
        let inside = 0;
        for (let c = 0; c < 8; c++) {
          v[c] = val[at(i + corner[c][0], j + corner[c][1], k + corner[c][2])];
          if (v[c] < 0) inside++;
        }
        if (inside === 0 || inside === 8) continue;
        let sx = 0, sy = 0, sz = 0, n = 0;
        for (const [a, b] of edges) {
          if (v[a] < 0 === v[b] < 0) continue;
          const t = v[a] / (v[a] - v[b]);
          sx += corner[a][0] + (corner[b][0] - corner[a][0]) * t;
          sy += corner[a][1] + (corner[b][1] - corner[a][1]) * t;
          sz += corner[a][2] + (corner[b][2] - corner[a][2]) * t;
          n++;
        }
        cell[cat(i, j, k)] = pos.length / 3;
        pos.push(lo[0] + (i + sx / n) * h, lo[1] + (j + sy / n) * h, lo[2] + (k + sz / n) * h);
      }

  // Snap each vertex onto the surface (two Newton steps) and take normals.
  const count = pos.length / 3;
  const positions = new Float32Array(pos);
  const normals = new Float32Array(count * 3);
  for (let p = 0; p < count; p++) {
    let x = positions[p * 3], y = positions[p * 3 + 1], z = positions[p * 3 + 2];
    for (let s = 0; s < 4; s++) {
      const d = f(x, y, z);
      const [gx, gy, gz] = gradient(f, x, y, z);
      x -= d * gx;
      y -= d * gy;
      z -= d * gz;
    }
    const [gx, gy, gz] = gradient(f, x, y, z);
    positions.set([x, y, z], p * 3);
    normals.set([gx, gy, gz], p * 3);
  }

  // One quad for every grid edge the surface crosses, from the four cells
  // around it, wound so it faces outwards.
  const tri: number[] = [];
  const quad = (a: number, b: number, c: number, d: number, axis: number, outward: number) => {
    if (a < 0 || b < 0 || c < 0 || d < 0) return;
    const P = positions;
    const e1 = [P[c * 3] - P[a * 3], P[c * 3 + 1] - P[a * 3 + 1], P[c * 3 + 2] - P[a * 3 + 2]];
    const e2 = [P[d * 3] - P[b * 3], P[d * 3 + 1] - P[b * 3 + 1], P[d * 3 + 2] - P[b * 3 + 2]];
    const nrm = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    if (nrm[axis] * outward >= 0) tri.push(a, b, c, a, c, d);
    else tri.push(a, d, c, a, c, b);
  };
  for (let k = 1; k < nz - 1; k++)
    for (let j = 1; j < ny - 1; j++)
      for (let i = 1; i < nx - 1; i++) {
        const s0 = val[at(i, j, k)] < 0;
        if (s0 !== val[at(i + 1, j, k)] < 0)
          quad(cell[cat(i, j, k)], cell[cat(i, j - 1, k)], cell[cat(i, j - 1, k - 1)], cell[cat(i, j, k - 1)], 0, s0 ? 1 : -1);
        if (s0 !== val[at(i, j + 1, k)] < 0)
          quad(cell[cat(i, j, k)], cell[cat(i - 1, j, k)], cell[cat(i - 1, j, k - 1)], cell[cat(i, j, k - 1)], 1, s0 ? 1 : -1);
        if (s0 !== val[at(i, j, k + 1)] < 0)
          quad(cell[cat(i, j, k)], cell[cat(i - 1, j, k)], cell[cat(i - 1, j - 1, k)], cell[cat(i, j - 1, k)], 2, s0 ? 1 : -1);
      }
  return { positions, normals, indices: new Uint32Array(tri) };
}
