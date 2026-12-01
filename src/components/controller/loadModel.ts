// Loads a ready-made DualSense model (public/models/dualsense.glb) and fits
// it into the controller's own frame: millimetres, 160 mm wide, x to the
// right, y up out of the face, z towards the player. Every part is baked
// into that frame so the vibration shader can read positions directly.
//
// The model is "Playstation 5 Dualsense" by AHarmlessPotato, CC BY 4.0
// (see public/models/CREDITS.md).
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { MeshoptDecoder } from "three/examples/jsm/libs/meshopt_decoder.module.js";
import { addVibration, vibeUniforms, type ControllerModel } from "./build";

export const MODEL_URL = "/models/dualsense.glb";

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
    for (let i = 0; i < a.count; i++) for (let c = 0; c < a.itemSize; c++) out[i * a.itemSize + c] = a.getComponent(i, c);
    g.setAttribute(name, new THREE.BufferAttribute(out, a.itemSize));
  }
  return g;
}

/** Parts that stay clean of dots: this file's buttons, sticks and
 * triggers. The dots belong to the shell the hands hold. */
const NO_DOTS = new Set(["1001"]);
/** This file's back shell, which some editions have in another colour. */
const BACK_SHELL = "1002";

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
  const mats = new Map<THREE.Material, THREE.MeshStandardMaterial>();
  const lightbar: THREE.MeshStandardMaterial[] = [];

  const convert = (src: THREE.Material): THREE.Material => {
    if (!(src instanceof THREE.MeshStandardMaterial)) return src;
    let m = mats.get(src);
    if (!m) {
      m = src.clone();
      // The export marks two parts "blend", so the loader draws them
      // see-through without depth and the back shell shows through the
      // face. A real controller is solid.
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
    geoms.push(g);
    const material = Array.isArray(mesh.material) ? mesh.material.map(convert) : convert(mesh.material);
    group.add(new THREE.Mesh(g, material));
  });

  return {
    group,
    uniforms,
    lightbar,
    playerLed: null,
    dispose: () => {
      geoms.forEach((g) => g.dispose());
      mats.forEach((m) => {
        for (const v of Object.values(m)) if (v instanceof THREE.Texture) v.dispose();
        m.dispose();
      });
    },
  };
}
