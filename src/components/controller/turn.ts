// How the controller is turned and zoomed on its own page, where the person moves it instead of
// the real one.
import * as THREE from "three";
import { calm } from "../../lib/motion";

/** Around its upright, towards you, how near, and which part of the picture a close view shows
 *  (0..1 across and down). */
interface Pose {
  yaw: number;
  pitch: number;
  zoom: number;
  cx: number;
  cy: number;
}

const FACE: Pose = { yaw: 0, pitch: 0, zoom: 1, cx: 0.5, cy: 0.5 };
/** A little from the side, so that its shape shows. */
const START: Pose = { ...FACE, yaw: -0.22, pitch: -0.05 };
const NEAREST = 4;
const STEEPEST = 1.45;
const TURN = 2 * Math.PI;

const UPRIGHT = new THREE.Vector3(0, 0, 1);
const ACROSS = new THREE.Vector3(1, 0, 0);

export class Turn {
  private now = { ...START };
  private to = { ...START };
  private shown = "";

  /** The pose as a rotation of a controller that faces the camera. */
  rotation(): THREE.Quaternion {
    const q = new THREE.Quaternion().setFromAxisAngle(ACROSS, this.now.pitch);
    return q.multiply(new THREE.Quaternion().setFromAxisAngle(UPRIGHT, this.now.yaw));
  }

  /** Which side is towards you. */
  side(): "front" | "back" {
    return Math.cos(this.to.yaw) * Math.cos(this.to.pitch) >= 0 ? "front" : "back";
  }

  /** Turned by hand: it follows at once. */
  drag(dx: number, dy: number) {
    this.to.yaw -= dx * 0.009;
    this.to.pitch = THREE.MathUtils.clamp(this.to.pitch + dy * 0.009, -STEEPEST, STEEPEST);
    this.now.yaw = this.to.yaw;
    this.now.pitch = this.to.pitch;
  }

  /** Turns to a side, the shorter way round. */
  face(side: "front" | "back", keepZoom = false) {
    const want = side === "front" ? 0 : Math.PI;
    const yaw = want + Math.round((this.to.yaw - want) / TURN) * TURN;
    this.to = keepZoom ? { ...this.to, yaw, pitch: 0 } : { ...FACE, yaw };
  }

  /** Nearer or further, keeping what's at (x, y) of the picture where it is. */
  nearer(by: number, x = 0.5, y = 0.5) {
    const t = this.to;
    const zoom = THREE.MathUtils.clamp(t.zoom * by, 1, NEAREST);
    const half = 0.5 / zoom;
    const keep = (c: number, at: number) => THREE.MathUtils.clamp(c + (at - 0.5) * (1 / t.zoom - 1 / zoom), half, 1 - half);
    this.to = { ...t, zoom, cx: keep(t.cx, x), cy: keep(t.cy, y) };
  }

  get near() {
    return this.to.zoom > 1.01;
  }

  /** Eases on and sets the camera. */
  step(dt: number, camera: THREE.PerspectiveCamera, w: number, h: number) {
    const k = calm.matches ? 1 : 1 - Math.exp(-dt / 0.09);
    for (const key of Object.keys(this.now) as (keyof Pose)[]) {
      const far = this.to[key] - this.now[key];
      this.now[key] = Math.abs(far) < 1e-4 ? this.to[key] : this.now[key] + far * k;
    }
    const { zoom, cx, cy } = this.now;
    const key = [zoom, cx, cy, w, h].join();
    if (key === this.shown) return;
    this.shown = key;
    if (zoom === 1) camera.clearViewOffset();
    else camera.setViewOffset(w, h, (cx - 0.5 / zoom) * w, (cy - 0.5 / zoom) * h, w / zoom, h / zoom);
  }
}
