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

/** Turns the file's pose (face towards the viewer, grips down) into ours. */
const FILE_TO_CONTROLLER = new THREE.Euler(-Math.PI / 2, 0, 0);

/** Where the fitted model's extremes land, matching the procedural layout
 * (back of the bumpers, tops of the sticks). */
const BACK_Z = -55;
const TOP_Y = 26;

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
      if (isGlow(m)) lightbar.push(m);
      else addVibration(m, uniforms, false);
      mats.set(src, m);
    }
    return m;
  };

  scene.traverse((o) => {
    const mesh = o as THREE.Mesh;
    if (!mesh.isMesh) return;
    const m = fit.clone().multiply(mesh.matrixWorld);
    const g = mesh.geometry.clone();
    g.applyMatrix4(m);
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
