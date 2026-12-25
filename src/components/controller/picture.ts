// A picture of the controller as it's shown now, to save.
import * as THREE from "three";
import { loadImage } from "../../lib/shareCard";
import type { Scene } from "./scene";
import { tx } from "../../i18n";

const W = 1600;
const H = 1200;

export async function takePicture(s: Scene, name: string): Promise<Blob> {
  const logo = await loadImage("/logo.svg");
  if (!s.model) throw new Error(tx("The controller isn't ready yet. Try again in a moment."));
  const css = getComputedStyle(document.documentElement);
  const c = document.createElement("canvas");
  [c.width, c.height] = [W, H];
  const g = c.getContext("2d")!;
  g.fillStyle = css.getPropertyValue("--bg-solid");
  g.fillRect(0, 0, W, H);

  const camera = new THREE.PerspectiveCamera(s.camera.fov, W / H, s.camera.near, s.camera.far);
  const far = 90 / Math.tan((s.camera.fov * Math.PI) / 360);
  camera.position.copy(s.camera.position).setLength(far);
  camera.lookAt(0, -2, 0);
  const ratio = s.renderer.getPixelRatio();
  s.renderer.setPixelRatio(1);
  s.renderer.setSize(W, H, false);
  s.renderer.render(s.scene, camera);
  // Read before the page draws again: the renderer's own picture doesn't last.
  g.drawImage(s.renderer.domElement, 0, -30);
  s.renderer.setPixelRatio(ratio);
  s.fit();

  g.textBaseline = "middle";
  g.fillStyle = css.getPropertyValue("--text");
  g.font = `500 44px ${css.getPropertyValue("--font-display")}`;
  g.fillText(name, 64, H - 72, W - 520);
  g.fillStyle = css.getPropertyValue("--text-2");
  g.font = `560 30px ${css.getPropertyValue("--font")}`;
  g.textAlign = "right";
  g.fillText("PalmSong", W - 64, H - 72);
  if (logo) g.drawImage(logo, W - 64 - g.measureText("PalmSong").width - 68, H - 98, 52, 52);
  return new Promise((done, fail) => c.toBlob((b) => (b ? done(b) : fail(new Error(tx("The picture couldn't be made.")))), "image/png"));
}
