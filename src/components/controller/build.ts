// Builds the DualSense model: the body from its distance field, and every part placed on its
// surface. In millimetres; the caller scales.
//
// The body's shader paints the two-tone shell and the vibrations: dots that fill outwards through
// each grip with that hand's strength, and rings on drum hits.
import * as THREE from "three";
import type { SkinPart } from "./skin";
import { STICKER_GLSL, stickerUniforms, type StickerUniforms } from "./stickers";
import { BODY_BOUNDS, LAYOUT, body, surfaceNets, topAt, type MeshData } from "./sdf";

export const COLOURS = {
  shell: "#ebe7e3",
  core: "#161418",
  button: "#1c1a1f",
  clear: "#e4e2e6",
  symbol: "#86828c",
  pad: "#efece8",
  stick: "#1a181c",
  knurl: "#2b292e",
};

/** What the frame loop drives every frame. */
type VibeUniforms = StickerUniforms & {
  uHandL: { value: THREE.Vector4 };
  uHandR: { value: THREE.Vector4 };
  uColL: { value: THREE.Color };
  uColR: { value: THREE.Color };
  uDrumLight: { value: THREE.Color };
  uDrumDark: { value: THREE.Color };
  uShell: { value: THREE.Color };
  uCore: { value: THREE.Color };
  /** The ready-made model's body colour: 0 keeps its own white. */
  uTint: { value: number };
  uWing: { value: THREE.Color };
  uWingCore: { value: THREE.Color };
  uButtons: { value: THREE.Color };
  uBack: { value: THREE.Color };
  /** Controls on the ready-made model, by part id (see loadModel's partOf): how pressed (and
   *  glowing) each is (0..1), each stick's tilt and the triggers' swing as rotations, and how
   *  far each stick is clicked in. */
  uPress: { value: number[] };
  uStick: { value: THREE.Matrix3[] };
  uStickPivot: { value: THREE.Vector3[] };
  uStickDown: { value: THREE.Vector2 };
  uTrig: { value: THREE.Matrix3[] };
  uTrigPivot: { value: THREE.Vector3[] };
  uPressGlow: { value: THREE.Color };
  /** Touchpad fingers and their trails: x, z on the model and strength (0 = unused),
   *  TOUCH_TRAIL points each; and the pad's extent on the model (x min, x max, z min, z max). */
  uTouch: { value: THREE.Vector3[] };
  uPadBox: { value: THREE.Vector4 };
};

/** Trail points kept per touchpad finger. */
export const TOUCH_TRAIL = 6;

/** Number of part ids (0 = not a control). */
export const PARTS = 20;

/** What a patched material is: the procedural body (two-tone, dots), the model's top or back
 *  shell (recoloured, dots), or its buttons and sticks (recoloured). */
type VibeKind = "procedural" | "shell" | "back" | "parts";

export type ControllerModel = {
  group: THREE.Group;
  uniforms: VibeUniforms;
  /** Materials that glow with the light bar. */
  lightbar: THREE.MeshStandardMaterial[];
  playerLed: THREE.MeshStandardMaterial | null;
  /** What stickers lie on, and what sticks out of it. */
  skin: SkinPart[];
  dispose: () => void;
};

let bodyCache: MeshData | null = null;

/** The body mesh is the slow part, so build it once per session. */
function bodyMesh(): MeshData {
  if (!bodyCache) bodyCache = surfaceNets(body, BODY_BOUNDS.lo, BODY_BOUNDS.hi, 1.0);
  return bodyCache;
}

const SHELL_GLSL = /* glsl */ `
uniform vec4 uHandL;
uniform vec4 uHandR;
uniform vec3 uColL;
uniform vec3 uColR;
uniform vec3 uDrumLight;
uniform vec3 uDrumDark;
uniform vec3 uShell;
uniform vec3 uCore;
uniform float uTint;
uniform vec3 uWing;
uniform vec3 uWingCore;
uniform vec3 uButtons;
uniform vec3 uBack;
varying vec3 vLocal;
varying vec3 vLocalN;

// The black core seen from above: the middle below the touchpad and down the inner side of each
// grip. Its edge as |x| for each z, traced from a photo.
float coreEdge(float z) {
  if (z < -20.0) return 36.5;
  if (z < 14.0) return 46.5 + 0.38 * z - 0.006 * z * z;
  return 50.6 + (z - 14.0) * 0.07;
}
// One hand's vibration on the dot grid: fills outwards through the grip
// with the level, plus a ring that runs out after a drum hit.
vec4 handDots(vec3 cellCentre, float distInCell, vec4 h, vec3 col, vec3 drum) {
  float d = length(cellCentre.xz - h.xy);
  float keep = 1.0 - smoothstep(40.0, 48.0, d);
  float lit = clamp((h.z * 46.0 - d) / 8.0, 0.0, 1.0) * keep;
  float ring = 0.0;
  if (h.w < 0.32) {
    ring = (1.0 - smoothstep(0.0, 3.5, abs(d - (4.0 + h.w * 140.0)))) * (1.0 - h.w / 0.32) * keep;
  }
  float r = max(lit * 0.95, ring * 1.1);
  float w = fwidth(distInCell) + 0.06;
  float m = r > 0.05 ? 1.0 - smoothstep(r - w, r + w, distInCell) : 0.0;
  return vec4(ring > lit ? drum : col, m);
}
`;

// Controls on the ready-made model move with the real ones: buttons sink in, sticks tilt about a
// point under the face, triggers swing about their hinge.
const PRESS_VERT_HEAD = /* glsl */ `
attribute float aPart;
uniform float uPress[${PARTS}];
uniform mat3 uStick[2];
uniform vec3 uStickPivot[2];
uniform vec2 uStickDown;
uniform mat3 uTrig[2];
uniform vec3 uTrigPivot[2];
varying float vPress;
varying float vPad;
`;
const PRESS_NORMAL = /* glsl */ `
  int nPart = int(aPart + 0.5);
  if (nPart == 11 || nPart == 12) objectNormal = uStick[nPart - 11] * objectNormal;
  else if (nPart == 7 || nPart == 8) objectNormal = uTrig[nPart - 7] * objectNormal;`;
const PRESS_VERT = /* glsl */ `
  int part = int(aPart + 0.5);
  vPress = part > 0 ? uPress[part] : 0.0;
  vPad = part == 14 ? 1.0 : 0.0;
  if (part == 11 || part == 12) {
    int k = part - 11;
    transformed = uStick[k] * (transformed - uStickPivot[k]) + uStickPivot[k];
    transformed.y -= 1.2 * (k == 0 ? uStickDown.x : uStickDown.y);
  } else if (part == 7 || part == 8) {
    int k = part - 7;
    transformed = uTrig[k] * (transformed - uTrigPivot[k]) + uTrigPivot[k];
  } else if (part > 0) {
    transformed.y -= (part == 14 ? 0.8 : 1.3) * vPress;
  }`;

// A soft spot of light under each finger on the touchpad, with its trail.
const TOUCH_FRAG = /* glsl */ `
  if (vPad > 0.5) {
    float touchGlow = 0.0;
    for (int i = 0; i < ${2 * TOUCH_TRAIL}; i++) {
      vec3 t = uTouch[i];
      if (t.z > 0.01) touchGlow = max(touchGlow, t.z * (1.0 - smoothstep(1.2, 4.5, length(vLocal.xz - t.xy))));
    }
    // Paler than the press glow so it shows on any body colour.
    totalEmissiveRadiance += mix(uPressGlow, vec3(1.0), 0.5) * touchGlow * 1.4;
  }`;

/** Patch three's standard shader on `mat` with the vibration dots (and the procedural body's
 *  two-tone paint). Geometry must be in the controller's millimetre frame. */
export function addVibration(mat: THREE.MeshStandardMaterial, uniforms: VibeUniforms, kind: VibeKind) {
  mat.onBeforeCompile = (sh) => {
    Object.assign(sh.uniforms, uniforms);
    const controls = kind === "shell" || kind === "parts";
    sh.vertexShader =
      "varying vec3 vLocal;\nvarying vec3 vLocalN;\n" +
      (controls ? PRESS_VERT_HEAD : "") +
      sh.vertexShader
        .replace("#include <beginnormal_vertex>", "#include <beginnormal_vertex>" + (controls ? PRESS_NORMAL : ""))
        .replace(
          "#include <begin_vertex>",
          "#include <begin_vertex>\nvLocal = position;\nvLocalN = normal;" + (controls ? PRESS_VERT : ""),
        );
    // The model's white texture takes the body colour, scaled against plain white plastic to keep
    // its shading and marks; its black core takes the core colour.
    const lum = /* glsl */ `
  float lum = dot(diffuseColor.rgb, vec3(0.3333));
  float light = smoothstep(0.12, 0.35, lum);`;
    const tint =
      kind === "shell" || kind === "back"
        ? /* glsl */ `${lum}
  vec3 tinted = mix(uWingCore * (0.6 + 6.0 * lum), ${kind === "back" ? "uBack" : "uWing"} * min(lum / 0.82, 1.15), light);
  diffuseColor.rgb = mix(diffuseColor.rgb, tinted, uTint);`
        : kind === "parts"
          ? /* glsl */ `${lum}
  diffuseColor.rgb = mix(diffuseColor.rgb, uButtons * min(lum / 0.82, 1.15), light * uTint);`
          : "";
    const shell = kind === "procedural"
      ? /* glsl */ `
  float cd = abs(vLocal.x) - coreEdge(vLocal.z);
  float cw = fwidth(cd) + 0.05;
  float core = 1.0 - smoothstep(-cw, cw, cd);
  float sw = fwidth(ln.y) + 0.01;
  float under = 1.0 - smoothstep(-0.42 - sw, -0.42 + sw, ln.y);
  float dark = max(core, under);
  diffuseColor.rgb = mix(uShell, uCore, dark);`
      : /* glsl */ `
  float dark = 1.0 - smoothstep(0.25, 0.45, dot(diffuseColor.rgb, vec3(0.3333)));`;
    // Stickers lie on the paint and under the dots, so what the hands feel always shows. The
    // touchpad is part of the front shell and stays clean.
    const stuck =
      kind === "parts"
        ? ""
        : /* glsl */ `
  vec4 stuck = stickers(vLocal, ln.y, ${kind === "back" ? "true" : kind === "shell" ? "false" : "ln.y < 0.0"});${kind === "shell" ? "\n  if (vPad > 0.5) stuck.a = 0.0;" : ""}
  diffuseColor.rgb = mix(diffuseColor.rgb, stuck.rgb, stuck.a);
  dark = mix(dark, 1.0 - smoothstep(0.25, 0.45, dot(stuck.rgb, vec3(0.3333))), stuck.a);`;
    sh.fragmentShader =
      SHELL_GLSL +
      (kind === "parts" ? "" : STICKER_GLSL) +
      sh.fragmentShader
        .replace(
          "#include <color_fragment>",
          /* glsl */ `#include <color_fragment>
  vec3 ln = normalize(vLocalN);${tint}${shell}${stuck}
  // Vibration dots, laid on a grid across whichever axis the surface
  // faces most, so they stay round on the grips' steep sides.
  float cellSize = 2.7;
  vec3 an = abs(ln);
  vec3 cc = vLocal;
  float din;
  if (an.y >= an.x && an.y >= an.z) {
    cc.xz = (floor(vLocal.xz / cellSize) + 0.5) * cellSize;
    din = length(vLocal.xz - cc.xz);
  } else if (an.x >= an.z) {
    cc.zy = (floor(vLocal.zy / cellSize) + 0.5) * cellSize;
    din = length(vLocal.zy - cc.zy);
  } else {
    cc.xy = (floor(vLocal.xy / cellSize) + 0.5) * cellSize;
    din = length(vLocal.xy - cc.xy);
  }
  float facing = ${kind === "parts" ? "0.0" : "1.0"};
  vec3 drum = mix(uDrumDark, uDrumLight, dark);
  vec4 L = handDots(cc, din, uHandL, uColL, drum);
  vec4 R = handDots(cc, din, uHandR, uColR, drum);
  vec4 dots = L.a >= R.a ? L : R;
  dots.a *= facing;
  diffuseColor.rgb = mix(diffuseColor.rgb, dots.rgb, dots.a);
  vec3 vibeEmit = dots.rgb * dots.a * 0.7;`,
        )
        .replace(
          "#include <emissivemap_fragment>",
          "#include <emissivemap_fragment>\n  totalEmissiveRadiance += vibeEmit;" +
            (controls ? "\n  totalEmissiveRadiance += uPressGlow * vPress * 0.9;" + TOUCH_FRAG : ""),
        );
    if (controls)
      sh.fragmentShader =
        `uniform vec3 uPressGlow;\nuniform vec3 uTouch[${2 * TOUCH_TRAIL}];\nvarying float vPress;\nvarying float vPad;\n` + sh.fragmentShader;
    if (kind !== "parts")
      sh.fragmentShader = sh.fragmentShader.replace("#include <roughnessmap_fragment>", "#include <roughnessmap_fragment>\n  roughnessFactor = mix(roughnessFactor, 0.5, stuck.a);");
    // The file's buttons are glossy and partly metallic, which reads as chrome once tinted dark;
    // tinted ones are satin plastic.
    if (kind === "parts")
      sh.fragmentShader = sh.fragmentShader
        .replace("#include <metalnessmap_fragment>", "#include <metalnessmap_fragment>\n  metalnessFactor *= 1.0 - uTint;")
        .replace(
          "#include <roughnessmap_fragment>",
          "#include <roughnessmap_fragment>\n  roughnessFactor = mix(roughnessFactor, max(roughnessFactor, 0.55), uTint);",
        );
  };
  mat.customProgramCacheKey = () => `vibe-${kind}`;
  return mat;
}

/** The procedural body's material: plastic with the shell paint. */
function shellMaterial(uniforms: VibeUniforms) {
  return addVibration(new THREE.MeshStandardMaterial({ color: "#ffffff", roughness: 0.55, metalness: 0 }), uniforms, "procedural");
}

/** The uniforms the frame loop drives, with the actuators in place. */
export function vibeUniforms(): VibeUniforms {
  return {
    ...stickerUniforms(),
    uHandL: { value: new THREE.Vector4(LAYOUT.actuatorL[0], LAYOUT.actuatorL[1], 0, 9) },
    uHandR: { value: new THREE.Vector4(LAYOUT.actuatorR[0], LAYOUT.actuatorR[1], 0, 9) },
    uColL: { value: new THREE.Color("#d3162f") },
    uColR: { value: new THREE.Color("#ff3d7f") },
    uDrumLight: { value: new THREE.Color("#f4ecea") },
    uDrumDark: { value: new THREE.Color("#2a1216") },
    uShell: { value: new THREE.Color(COLOURS.shell) },
    uCore: { value: new THREE.Color(COLOURS.core) },
    uTint: { value: 0 },
    uWing: { value: new THREE.Color(COLOURS.shell) },
    uWingCore: { value: new THREE.Color(COLOURS.core) },
    uButtons: { value: new THREE.Color(COLOURS.shell) },
    uBack: { value: new THREE.Color(COLOURS.shell) },
    uPress: { value: new Array(PARTS).fill(0) },
    uStick: { value: [new THREE.Matrix3(), new THREE.Matrix3()] },
    uStickPivot: { value: [new THREE.Vector3(-25, 5, -3), new THREE.Vector3(25, 5, -3)] },
    uStickDown: { value: new THREE.Vector2() },
    uTrig: { value: [new THREE.Matrix3(), new THREE.Matrix3()] },
    uTrigPivot: { value: [new THREE.Vector3(-49, -5, -50), new THREE.Vector3(49, -5, -50)] },
    uPressGlow: { value: new THREE.Color("#ff3d7f") },
    uTouch: { value: Array.from({ length: 2 * TOUCH_TRAIL }, () => new THREE.Vector3()) },
    uPadBox: { value: new THREE.Vector4(-31, 31, -54, -20) },
  };
}

const UP = new THREE.Vector3(0, 1, 0);

/** Put `obj` on the body's top surface at (x, z), lifted by `lift` along
 * the surface, its +y along the surface normal, turned by `spin`. */
function place(obj: THREE.Object3D, x: number, z: number, lift = 0, spin = 0) {
  const t = topAt(body, x, z);
  if (!t) return obj;
  const n = new THREE.Vector3(...t.n);
  obj.quaternion.setFromUnitVectors(UP, n);
  if (spin) obj.quaternion.multiply(new THREE.Quaternion().setFromAxisAngle(UP, spin));
  obj.position.set(x, t.y, z).addScaledVector(n, lift);
  return obj;
}

/** A thin surface that hugs the body: `map(u, v)` gives (x, z) for u, v in 0..1, lifted by
 *  `lift`, with an optional skirt down its edge. */
function conformPatch(map: (u: number, v: number) => [number, number], nu: number, nv: number, lift: number, skirt: number) {
  const pos: number[] = [];
  const nrm: number[] = [];
  const idx: number[] = [];
  for (let j = 0; j <= nv; j++)
    for (let i = 0; i <= nu; i++) {
      const [x, z] = map(i / nu, j / nv);
      const t = topAt(body, x, z);
      const y = t ? t.y : 0;
      const n = t ? t.n : [0, 1, 0];
      pos.push(x + n[0] * lift, y + n[1] * lift, z + n[2] * lift);
      nrm.push(n[0], n[1], n[2]);
    }
  const row = nu + 1;
  for (let j = 0; j < nv; j++)
    for (let i = 0; i < nu; i++) {
      const a = j * row + i;
      idx.push(a, a + row, a + 1, a + 1, a + row, a + row + 1);
    }
  if (skirt > 0) {
    const ring: number[] = [];
    for (let i = 0; i < nu; i++) ring.push(i);
    for (let j = 0; j < nv; j++) ring.push(j * row + nu);
    for (let i = nu; i > 0; i--) ring.push(nv * row + i);
    for (let j = nv; j > 0; j--) ring.push(j * row);
    let cx = 0, cz = 0;
    for (const r of ring) {
      cx += pos[r * 3];
      cz += pos[r * 3 + 2];
    }
    cx /= ring.length;
    cz /= ring.length;
    // Each wall gets its own top and bottom vertices for a crisp edge.
    const topBase = pos.length / 3;
    for (const r of ring) {
      const x = pos[r * 3], y = pos[r * 3 + 1], z = pos[r * 3 + 2];
      const ol = Math.hypot(x - cx, z - cz) || 1;
      pos.push(x, y, z);
      nrm.push((x - cx) / ol, 0, (z - cz) / ol);
    }
    const bottomBase = pos.length / 3;
    for (const r of ring) {
      const x = pos[r * 3], y = pos[r * 3 + 1], z = pos[r * 3 + 2];
      const ol = Math.hypot(x - cx, z - cz) || 1;
      pos.push(x, y - skirt, z);
      nrm.push((x - cx) / ol, 0, (z - cz) / ol);
    }
    const n = ring.length;
    for (let k = 0; k < n; k++) {
      const a = topBase + k, b = topBase + ((k + 1) % n);
      const c = bottomBase + k, d = bottomBase + ((k + 1) % n);
      idx.push(a, c, b, b, c, d);
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(nrm, 3));
  g.setIndex(idx);
  return g;
}

/** A ribbon of `width` that hugs the body along a path of (x, z) points. */
function conformRibbon(path: [number, number][], width: number, lift: number) {
  const pts = new THREE.SplineCurve(path.map(([x, z]) => new THREE.Vector2(x, z))).getPoints(48);
  return conformPatch(
    (u, v) => {
      const i = Math.min(pts.length - 2, Math.floor(v * (pts.length - 1)));
      const f = v * (pts.length - 1) - i;
      const a = pts[i], b = pts[i + 1];
      const px = a.x + (b.x - a.x) * f, pz = a.y + (b.y - a.y) * f;
      const tx = b.x - a.x, tz = b.y - a.y;
      const tl = Math.hypot(tx, tz) || 1;
      const o = (u - 0.5) * width;
      // Offset to the path's right, so the ribbon's triangles face up.
      return [px + (tz / tl) * o, pz - (tx / tl) * o];
    },
    1,
    48,
    lift,
    0,
  );
}

/** Square to rounded square, so patches get soft corners. */
function squircle(a: number, b: number, n = 7): [number, number] {
  const m = Math.max(Math.abs(a), Math.abs(b));
  if (m < 1e-6) return [0, 0];
  const r = Math.pow(Math.pow(Math.abs(a), n) + Math.pow(Math.abs(b), n), 1 / n);
  return [(a * m) / r, (b * m) / r];
}

// The touchpad: 70 mm across at the top, a little narrower at the bottom,
// wrapping slightly over the back edge.
const PAD_TOP = -46;
const PAD_BOTTOM = -16;
const padHalfWidth = (t: number) => 35.2 - 2.7 * t;

function lathe(points: [number, number][], segments = 40) {
  return new THREE.LatheGeometry(
    points.map(([r, y]) => new THREE.Vector2(r, y)),
    segments,
  );
}

/** A profile in the side view (z, y) extruded across x, for the bumpers
 * and triggers. */
function sideProfile(points: [number, number][], width: number, bevel: number) {
  const s = new THREE.Shape();
  points.forEach(([z, y], i) => (i ? s.lineTo(-z, y) : s.moveTo(-z, y)));
  s.closePath();
  const g = new THREE.ExtrudeGeometry(s, {
    depth: width - bevel * 2,
    bevelEnabled: true,
    bevelThickness: bevel,
    bevelSize: bevel * 0.8,
    bevelSegments: 4,
    curveSegments: 16,
  });
  g.rotateY(Math.PI / 2);
  g.computeVertexNormals();
  return g;
}

/** Curve an extruded part so its middle bulges backwards (towards -z) by
 * `depth`, like the convex face of a trigger. */
function bendBack(g: THREE.BufferGeometry, width: number, depth: number) {
  const p = g.attributes.position;
  for (let i = 0; i < p.count; i++) {
    const u = (p.getX(i) / width) * 2 - 1;
    p.setZ(i, p.getZ(i) - depth * (1 - u * u));
  }
  g.computeVertexNormals();
}

function smoothLoop(points: [number, number][], samples = 40): [number, number][] {
  const curve = new THREE.SplineCurve(points.map(([a, b]) => new THREE.Vector2(a, b)));
  return curve.getPoints(samples).map((p) => [p.x, p.y]);
}

/** Points along an arc around (cz, cy) in the side view, angle in degrees
 * measured up from straight back. */
function arc(cz: number, cy: number, r: number, from: number, to: number, steps = 10): [number, number][] {
  const out: [number, number][] = [];
  for (let i = 0; i <= steps; i++) {
    const a = ((from + ((to - from) * i) / steps) * Math.PI) / 180;
    out.push([cz - r * Math.cos(a), cy + r * Math.sin(a)]);
  }
  return out;
}

export function buildController(): ControllerModel {
  const geoms: THREE.BufferGeometry[] = [];
  const mats: THREE.Material[] = [];
  const keep = <T extends THREE.BufferGeometry>(g: T) => (geoms.push(g), g);
  const mat = <T extends THREE.Material>(m: T) => (mats.push(m), m);
  const group = new THREE.Group();

  const uniforms = vibeUniforms();

  // Body.
  const bd = bodyMesh();
  const bg = keep(new THREE.BufferGeometry());
  bg.setAttribute("position", new THREE.BufferAttribute(bd.positions, 3));
  bg.setAttribute("normal", new THREE.BufferAttribute(bd.normals, 3));
  bg.setIndex(new THREE.BufferAttribute(bd.indices, 1));
  group.add(new THREE.Mesh(bg, mat(shellMaterial(uniforms))));

  const black = mat(new THREE.MeshStandardMaterial({ color: COLOURS.button, roughness: 0.4 }));
  const clear = mat(new THREE.MeshPhysicalMaterial({ color: COLOURS.clear, roughness: 0.22, clearcoat: 0.6, clearcoatRoughness: 0.2 }));
  const hole = mat(new THREE.MeshStandardMaterial({ color: "#050405", roughness: 0.9 }));
  const seam = mat(new THREE.MeshStandardMaterial({ color: "#4a4650", roughness: 0.8 }));
  const symbol = mat(new THREE.MeshStandardMaterial({ color: COLOURS.symbol, roughness: 0.45 }));
  const padMat = mat(new THREE.MeshStandardMaterial({ color: COLOURS.pad, roughness: 0.4 }));
  const stickMat = mat(new THREE.MeshStandardMaterial({ color: COLOURS.stick, roughness: 0.7 }));
  const knurl = mat(new THREE.MeshStandardMaterial({ color: COLOURS.knurl, roughness: 0.95 }));
  const lightbar = mat(new THREE.MeshStandardMaterial({ color: "#2a0a12", emissive: new THREE.Color("#ff3d7f"), emissiveIntensity: 1, roughness: 0.3 }));
  const playerLed = mat(new THREE.MeshStandardMaterial({ color: "#3a3638", emissive: new THREE.Color("#ffffff"), emissiveIntensity: 0, roughness: 0.3 }));

  // Touchpad.
  const pad = keep(
    conformPatch(
      (u, v) => {
        const [a, b] = squircle(u * 2 - 1, v * 2 - 1, 6);
        const t = (b + 1) / 2;
        return [a * padHalfWidth(t), PAD_TOP + (PAD_BOTTOM - PAD_TOP) * t];
      },
      44,
      36,
      0.8,
      1.8,
    ),
  );
  group.add(new THREE.Mesh(pad, padMat));

  // Light bar: down both sides of the touchpad and round its bottom corners.
  for (const side of [-1, 1]) {
    const hw0 = padHalfWidth(0.1) + 1.9;
    const hw1 = padHalfWidth(1) + 1.9;
    const path: [number, number][] = [
      [side * hw0, -43],
      [side * (hw0 - 0.6), -30],
      [side * hw1, -20],
      [side * (hw1 - 2.2), -15.2],
      [side * (hw1 - 7.5), -13.9],
    ];
    group.add(new THREE.Mesh(keep(conformRibbon(path, 1.3, 0.3)), lightbar));
  }

  // Player indicator under the touchpad, speaker holes below it.
  const ledGeo = keep(new THREE.CylinderGeometry(0.7, 0.7, 0.4, 16));
  for (let i = -2; i <= 2; i++) group.add(place(new THREE.Mesh(ledGeo, i === 0 ? playerLed : black), i * 3, -13.6, 0.05));
  const holeGeo = keep(new THREE.CylinderGeometry(0.62, 0.62, 0.3, 12));
  for (const z of [-8.6, -6.1])
    for (let i = 0; i < 6; i++) group.add(place(new THREE.Mesh(holeGeo, hole), (i - 2.5) * 2.5, z, 0.02));

  // Face buttons: clear domed caps with grey symbols.
  const capGeo = keep(lathe([[0, 2.7], [3.4, 2.65], [4.9, 2.35], [5.55, 1.7], [5.65, 0.4], [5.65, -2.5]]));
  const ring = keep(new THREE.RingGeometry(2.3, 2.85, 40).rotateX(-Math.PI / 2));
  const bar = keep(new THREE.BoxGeometry(5.6, 0.1, 0.55));
  const outline = (outer: [number, number][], inner: [number, number][]) => {
    const s = new THREE.Shape(outer.map(([a, b]) => new THREE.Vector2(a, b)));
    s.holes.push(new THREE.Path(inner.map(([a, b]) => new THREE.Vector2(a, b))));
    return keep(new THREE.ShapeGeometry(s).rotateX(-Math.PI / 2));
  };
  const sq = (r: number): [number, number][] => [[-r, -r], [r, -r], [r, r], [-r, r]];
  const squareRing = outline(sq(2.3), sq(1.75).reverse());
  const tri = (r: number): [number, number][] =>
    [0, 1, 2].map((k) => [Math.sin((k * 2 * Math.PI) / 3) * r, Math.cos((k * 2 * Math.PI) / 3) * r - 0.35]);
  const triRing = outline(tri(3.1), tri(2.4).reverse());
  // The dark gap each button sits in, which is what makes clear buttons
  // stand out from the white shell.
  const gap = keep(new THREE.RingGeometry(5.55, 6.05, 40).rotateX(-Math.PI / 2).translate(0, 0.45, 0));
  const faceButton = (dx: number, dz: number, kind: "tri" | "circle" | "cross" | "square") => {
    const b = new THREE.Group();
    b.add(new THREE.Mesh(capGeo, clear), new THREE.Mesh(gap, seam));
    const icon = new THREE.Group();
    if (kind === "circle") icon.add(new THREE.Mesh(ring, symbol));
    if (kind === "square") icon.add(new THREE.Mesh(squareRing, symbol));
    if (kind === "tri") icon.add(new THREE.Mesh(triRing, symbol));
    if (kind === "cross")
      for (const r of [1, -1]) {
        const a = new THREE.Mesh(bar, symbol);
        a.rotation.y = (r * Math.PI) / 4;
        icon.add(a);
      }
    icon.position.y = 2.74;
    b.add(icon);
    return place(b, LAYOUT.face[0] + dx, LAYOUT.face[1] + dz, -0.4);
  };
  const S = LAYOUT.faceSpacing;
  group.add(faceButton(0, -S, "tri"), faceButton(S, 0, "circle"), faceButton(0, S, "cross"), faceButton(-S, 0, "square"));

  // D-pad: four separate clear keys pointing at the centre, each with a
  // small arrow mark.
  const arrow = (() => {
    const s = new THREE.Shape();
    s.moveTo(-4.1, 14.4).lineTo(4.1, 14.4).lineTo(4.1, 8.2).lineTo(0, 4.3).lineTo(-4.1, 8.2).closePath();
    const g = new THREE.ExtrudeGeometry(s, { depth: 1.7, bevelEnabled: true, bevelThickness: 0.8, bevelSize: 0.8, bevelSegments: 3 });
    g.rotateX(-Math.PI / 2);
    g.translate(0, 0.3, 0);
    return keep(g);
  })();
  const arrowGap = (() => {
    const s = new THREE.Shape();
    s.moveTo(-4.75, 15.0).lineTo(4.75, 15.0).lineTo(4.75, 7.9).lineTo(0, 3.5).lineTo(-4.75, 7.9).closePath();
    return keep(new THREE.ShapeGeometry(s).rotateX(-Math.PI / 2).translate(0, 0.42, 0));
  })();
  const mark = (() => {
    const s = new THREE.Shape();
    s.moveTo(0, 12.6).lineTo(1.3, 10.6).lineTo(-1.3, 10.6).closePath();
    return keep(new THREE.ShapeGeometry(s).rotateX(-Math.PI / 2).translate(0, 2.85, 0));
  })();
  for (let k = 0; k < 4; k++) {
    const key = new THREE.Group();
    key.add(new THREE.Mesh(arrow, clear), new THREE.Mesh(mark, symbol), new THREE.Mesh(arrowGap, seam));
    group.add(place(key, LAYOUT.dpad[0], LAYOUT.dpad[1], -0.4, (k * Math.PI) / 2));
  }

  // Create and Options: small upright pills at the touchpad's top corners.
  const pill = keep(new THREE.CapsuleGeometry(1.4, 4.4, 6, 16).rotateX(Math.PI / 2).scale(1, 0.75, 1));
  group.add(place(new THREE.Mesh(pill, clear), LAYOUT.create[0], LAYOUT.create[1], 0.3));
  group.add(place(new THREE.Mesh(pill, clear), LAYOUT.options[0], LAYOUT.options[1], 0.3));

  // Sticks: a dark well, the stem, and the cap with its concave top and a
  // knurled rim.
  const well = keep(lathe([[0, 0.15], [13.4, 0.15], [13.9, -0.3], [13.9, -2]]));
  const stem = keep(new THREE.CylinderGeometry(4.4, 5.4, 8, 24).translate(0, 4, 0));
  const cap = keep(lathe([[0, 9.4], [6, 9.7], [8.3, 10.4], [9.4, 10.7], [10.1, 10.3], [10.6, 9.3], [10.2, 7.8], [8, 7.1], [4.4, 7.0]], 48));
  const capRim = keep(new THREE.TorusGeometry(10.1, 1.15, 10, 64).rotateX(Math.PI / 2).translate(0, 9.5, 0));
  for (const [x, z] of [LAYOUT.stickL, LAYOUT.stickR]) {
    const st = new THREE.Group();
    st.add(new THREE.Mesh(well, black), new THREE.Mesh(stem, stickMat), new THREE.Mesh(cap, stickMat), new THREE.Mesh(capRim, knurl));
    group.add(place(st, x, z, -0.3));
  }

  // PS button, the mute button and the microphone hole under it.
  const psGeo = keep(lathe([[0, 1.6], [2.6, 1.5], [3.8, 1.1], [4.1, 0.3], [4.1, -1]]));
  group.add(place(new THREE.Mesh(psGeo, black), LAYOUT.ps[0], LAYOUT.ps[1], -0.4));
  const muteGeo = keep(new THREE.CapsuleGeometry(1.1, 7, 6, 16).rotateZ(Math.PI / 2).scale(1, 0.6, 1));
  group.add(place(new THREE.Mesh(muteGeo, clear), LAYOUT.mute[0], LAYOUT.mute[1], 0.15));
  group.add(place(new THREE.Mesh(holeGeo, hole), 0, LAYOUT.mute[1] + 5.5, 0.02));

  // Bumpers: slim bars curving over the back edge, which rounds about (z -37, y -0.6) with radius
  // 13.5. Triggers: curved paddles below them.
  const bumper = keep(sideProfile([...arc(-37, -0.6, 16.6, 4, 44), ...arc(-37, -0.6, 13.8, 44, 4)], 24, 1.2));
  const trigger = keep(
    sideProfile(
      smoothLoop(
        [[-49.5, -2.5], [-54.5, -4.5], [-58.2, -10.5], [-59, -18.5], [-56.8, -25.5], [-53.4, -27], [-53.8, -19.5], [-53.4, -12.5], [-51.2, -7.5], [-49.5, -2.5]],
        48,
      ),
      21,
      2.2,
    ),
  );
  bendBack(trigger, 21, 1.6);
  bendBack(bumper, 24, 1.0);
  for (const side of [-1, 1]) {
    const b = new THREE.Mesh(bumper, black);
    b.position.x = side > 0 ? 40 : -64;
    const t = new THREE.Mesh(trigger, black);
    t.position.x = side > 0 ? 42 : -63;
    group.add(b, t);
  }

  return {
    group,
    uniforms,
    lightbar: [lightbar],
    playerLed,
    skin: [
      { geometry: bg, is: "front" },
      { geometry: bg, is: "back" },
    ],
    dispose: () => {
      geoms.forEach((g) => g.dispose());
      mats.forEach((m) => m.dispose());
    },
  };
}
