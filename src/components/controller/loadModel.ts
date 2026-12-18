// Loads the ready-made DualSense model (public/models/dualsense.glb) into the controller's frame:
// millimetres, 160 wide, x right, y up out of the face, z towards the player. Baked in, so the
// vibration shader can read positions directly.
//
// "Playstation 5 Dualsense" by AHarmlessPotato, CC BY 4.0 (see public/models/CREDITS.md).
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { MeshoptDecoder } from "three/examples/jsm/libs/meshopt_decoder.module.js";
import { addVibration, vibeUniforms, type ControllerModel } from "./build";
import type { SkinPart } from "./skin";

const MODEL_URL = "/models/dualsense.glb";

/** Turns the file's pose (face away from the viewer, grips down) into ours:
 * stood face up, then rolled over about the grips' axis. */
const FILE_TO_CONTROLLER = new THREE.Euler(-Math.PI / 2, 0, Math.PI, "ZYX");

/** Where the fitted model's extremes land, matching the procedural layout
 * (back of the bumpers, tops of the sticks). */
const BACK_Z = -55;
const TOP_Y = 26;

/** Plain float copies of a geometry's attributes: the file stores them as
 * normalised integers, which would clamp to -1..1 once the fit is baked in. */
function toFloat(src: THREE.BufferGeometry) {
  const g = src.clone();
  for (const [name, a] of Object.entries(g.attributes)) {
    if (a.array instanceof Float32Array && !(a as THREE.BufferAttribute).normalized) continue;
    const out = new Float32Array(a.count * a.itemSize);
    const get = [a.getX, a.getY, a.getZ, a.getW].slice(0, a.itemSize).map((f) => f.bind(a));
    get.forEach((f, c) => {
      for (let i = 0; i < a.count; i++) out[i * a.itemSize + c] = f(i);
    });
    g.setAttribute(name, new THREE.BufferAttribute(out, a.itemSize));
  }
  return g;
}

/** Parts that stay clean of dots: this file's buttons, sticks and
 * triggers. The dots belong to the shell the hands hold. */
const NO_DOTS = new Set(["1001"]);
/** This file's back shell, which some editions have in another colour. */
const BACK_SHELL = "1002";
/** The touchpad's part id. */
const PAD = 14;

/** Which control a piece of the model is, by where it sits: the button bits of
 *  MeterFrame.buttons plus one (1 square ... 15 mute), then 16..19 for the D-pad up, right,
 *  down, left. */
function partOf(material: string, c: number[], size: number[]): number {
  const [x, y, z] = c;
  const ax = Math.abs(x);
  if (material === "1011") return size[0] > 50 && size[0] < 80 && z < -25 ? PAD : 0;
  if (material !== "1001") return 0;
  if (Math.abs(x + 50) <= 10 && Math.abs(z + 25) <= 10 && y > 12) {
    const dx = x + 50, dz = z + 25;
    return Math.abs(dz) > Math.abs(dx) ? (dz < 0 ? 16 : 18) : dx > 0 ? 17 : 19;
  }
  if (Math.abs(x - 50) <= 14 && Math.abs(z + 25) <= 14 && y > 12) {
    const dx = x - 50, dz = z + 25;
    return Math.abs(dz) > Math.abs(dx) ? (dz < 0 ? 4 : 2) : dx > 0 ? 3 : 1;
  }
  if (Math.abs(ax - 25) < 4 && Math.abs(z + 3) < 4 && y > 14) return x < 0 ? 11 : 12;
  if (ax < 8 && z > -12 && z < 1 && y > 10 && size[0] < 14) return 13;
  if (ax < 2 && Math.abs(z - 5) < 2 && Math.abs(y - 10) < 2) return 15;
  if (Math.abs(ax - 37) < 3 && Math.abs(z + 42) < 4) return x < 0 ? 9 : 10;
  if (Math.abs(ax - 49) < 6 && Math.abs(z + 45) < 6 && y < -8) return x < 0 ? 7 : 8;
  if (Math.abs(ax - 49) < 6 && Math.abs(z + 49) < 5 && y > -4 && y < 10) return x < 0 ? 5 : 6;
  return 0;
}

/** Tag every vertex with the control it belongs to (attribute aPart),
 * finding the model's separate pieces by welding shared positions. */
function tagParts(g: THREE.BufferGeometry, material: string) {
  const p = g.attributes.position;
  const idx = g.index?.array;
  const part = new Float32Array(p.count);
  if (idx) {
    const weld = new Map<number, number>();
    // A twentieth of a millimetre, and 13 bits a side: room for 400 mm.
    const step = (v: number) => Math.round(v * 20) + 4096;
    const id = new Int32Array(p.count);
    for (let i = 0; i < p.count; i++) {
      const k = (step(p.getX(i)) * 8192 + step(p.getY(i))) * 8192 + step(p.getZ(i));
      let w = weld.get(k);
      if (w === undefined) weld.set(k, (w = weld.size));
      id[i] = w;
    }
    const up = new Int32Array(weld.size).map((_, i) => i);
    const find = (a: number) => {
      while (up[a] !== a) a = up[a] = up[up[a]];
      return a;
    };
    for (let t = 0; t < idx.length; t += 3) {
      const a = find(id[idx[t]]);
      up[find(id[idx[t + 1]])] = a;
      up[find(id[idx[t + 2]])] = a;
    }
    const box = new Map<number, { lo: number[]; hi: number[] }>();
    for (let i = 0; i < p.count; i++) {
      const r = find(id[i]);
      let b = box.get(r);
      if (!b) box.set(r, (b = { lo: [1e9, 1e9, 1e9], hi: [-1e9, -1e9, -1e9] }));
      const v = [p.getX(i), p.getY(i), p.getZ(i)];
      for (let k = 0; k < 3; k++) {
        b.lo[k] = Math.min(b.lo[k], v[k]);
        b.hi[k] = Math.max(b.hi[k], v[k]);
      }
    }
    const partOfRoot = new Map<number, number>();
    for (const [r, b] of box) {
      const c = [0, 1, 2].map((k) => (b.lo[k] + b.hi[k]) / 2);
      partOfRoot.set(r, partOf(material, c, [0, 1, 2].map((k) => b.hi[k] - b.lo[k])));
    }
    for (let i = 0; i < p.count; i++) part[i] = partOfRoot.get(find(id[i])) ?? 0;
  }
  g.setAttribute("aPart", new THREE.BufferAttribute(part, 1));
}

function isGlow(m: THREE.MeshStandardMaterial) {
  const e = m.emissive;
  return (e && e.r + e.g + e.b > 0.15) || /light|led|glow|emiss/i.test(m.name);
}

export async function loadControllerModel(url = MODEL_URL): Promise<ControllerModel | null> {
  const loader = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder);
  let scene: THREE.Group;
  try {
    scene = (await loader.loadAsync(url)).scene;
  } catch {
    return null;
  }
  scene.rotation.copy(FILE_TO_CONTROLLER);
  scene.updateMatrixWorld(true);
  const box = new THREE.Box3().setFromObject(scene);
  const size = box.getSize(new THREE.Vector3());
  const k = 160 / size.x;
  const centreX = (box.min.x + box.max.x) / 2;
  const fit = new THREE.Matrix4()
    .makeTranslation(-centreX * k, TOP_Y - box.max.y * k, BACK_Z - box.min.z * k)
    .multiply(new THREE.Matrix4().makeScale(k, k, k));

  const uniforms = vibeUniforms();
  const group = new THREE.Group();
  const geoms: THREE.BufferGeometry[] = [];
  const skin: SkinPart[] = [];
  const mats = new Map<THREE.Material, THREE.MeshStandardMaterial>();
  const lightbar: THREE.MeshStandardMaterial[] = [];

  const convert = (src: THREE.Material): THREE.Material => {
    if (!(src instanceof THREE.MeshStandardMaterial)) return src;
    let m = mats.get(src);
    if (!m) {
      m = src.clone();
      // The export marks two parts "blend", which would show the back shell through the face. A
      // real controller is solid.
      m.transparent = false;
      m.depthWrite = true;
      m.alphaTest = 0.5;
      // A glow map marks the light bar inside a bigger part, which still
      // carries the dots; a part that glows all over is only light.
      if (isGlow(m)) lightbar.push(m);
      if (NO_DOTS.has(m.name)) addVibration(m, uniforms, "parts");
      else if (m.emissiveMap || !isGlow(m)) addVibration(m, uniforms, m.name === BACK_SHELL ? "back" : "shell");
      mats.set(src, m);
    }
    return m;
  };

  scene.traverse((o) => {
    const mesh = o as THREE.Mesh;
    if (!mesh.isMesh) return;
    const m = fit.clone().multiply(mesh.matrixWorld);
    const g = toFloat(mesh.geometry);
    g.applyMatrix4(m);
    // applyMatrix4 leaves tangents alone; the normal maps need them turned too.
    const tan = g.attributes.tangent as THREE.BufferAttribute | undefined;
    if (tan) {
      const r = new THREE.Matrix3().setFromMatrix4(m);
      const flip = Math.sign(m.determinant());
      const v = new THREE.Vector3();
      for (let i = 0; i < tan.count; i++) {
        v.fromBufferAttribute(tan, i).applyMatrix3(r).normalize();
        tan.setXYZW(i, v.x, v.y, v.z, tan.getW(i) * flip);
      }
    }
    // A mirrored transform turns triangles inside out once baked in.
    if (m.determinant() < 0 && g.index) {
      const idx = g.index.array;
      for (let i = 0; i < idx.length; i += 3) {
        const t = idx[i + 1];
        idx[i + 1] = idx[i + 2];
        idx[i + 2] = t;
      }
      g.index.needsUpdate = true;
    }
    if (!g.attributes.normal) g.computeVertexNormals();
    const name = Array.isArray(mesh.material) ? "" : mesh.material.name;
    tagParts(g, name);
    geoms.push(g);
    skin.push(NO_DOTS.has(name) ? { geometry: g, is: "control" } : name === BACK_SHELL ? { geometry: g, is: "back" } : { geometry: g, is: "front", pad: PAD });
    const material = Array.isArray(mesh.material) ? mesh.material.map(convert) : convert(mesh.material);
    group.add(new THREE.Mesh(g, material));
  });

  // Where the touchpad sits, for drawing fingers on it.
  const pad = new THREE.Box3();
  for (const g of geoms) {
    const part = g.attributes.aPart;
    const p = g.attributes.position;
    for (let i = 0; i < p.count; i++) if (part.getX(i) === PAD) pad.expandByPoint(new THREE.Vector3().fromBufferAttribute(p, i));
  }
  if (!pad.isEmpty()) uniforms.uPadBox.value.set(pad.min.x + 1, pad.max.x - 1, pad.min.z + 1, pad.max.z - 1);

  return {
    group,
    uniforms,
    lightbar,
    playerLed: null,
    skin,
    dispose: () => {
      geoms.forEach((g) => g.dispose());
      mats.forEach((m) => {
        for (const v of Object.values(m)) if (v instanceof THREE.Texture) v.dispose();
        m.dispose();
      });
    },
  };
}
