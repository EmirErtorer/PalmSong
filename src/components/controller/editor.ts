// Moving stickers on the controller by hand: which one is picked, dragging it over the shell, and
// the outline and handle round it. While one moves, only a few numbers on the graphics card
// change; the look is saved when it's let go.
import * as THREE from "three";
import { wake } from "../../lib/frames";
import { BIGGEST, MOST, SMALLEST, changeLook, lookOn, type Side, type Sticker } from "../../lib/looks";
import type { Scene } from "./scene";
import { cast, nearestFree, outwards, type Skin } from "./skin";
import { frameOf } from "./stickers";

/** How far the pointer goes before it counts as dragging (px). */
const SLACK = 4;
/** A change by slider or key is saved once it has rested this long (ms). */
const SETTLE = 350;
/** Frames slower than this while dragging (s) are drawn with fewer pixels. */
const SLOW = 1 / 40;
/** After this many of them. */
const MANY = 8;
const COARSE = Infinity;

/** What it tells the page. */
export interface Tell {
  /** Another sticker is picked, or the picked one changed. */
  picked: (s: Sticker | null) => void;
  /** Another side is towards you. */
  side: (side: Side) => void;
}

type Drag =
  | { is: "turn"; x: number; y: number; moved: boolean }
  | { is: "move"; x: number; y: number; moved: boolean; dx: number; dz: number; from: Sticker }
  | { is: "new"; from: Sticker }
  | { is: "handle"; from: Sticker; angle: number; far: number };

export class Editor {
  private picked: string | null = null;
  /** The stickers stay put: the pointer only turns the controller. One that's picked from the list
   *  can still be moved. */
  locked = false;
  private drag: Drag | null = null;
  private timer = 0;
  /** What the outline was last drawn for; null to draw it anew. */
  private drawnAs: string | null = null;
  private sideShown: Side = "front";
  private slow = 0;
  private lastFrame = 0;
  private undo: (() => void)[] = [];

  /** `box` holds the outline (a path) and the handle over the picture. */
  constructor(
    private s: Scene,
    private host: HTMLElement,
    private box: { path: SVGPathElement; handle: HTMLElement },
    private tell: Tell,
  ) {
    const listen = <K extends keyof HTMLElementEventMap>(to: HTMLElement | Window, type: K, f: (e: HTMLElementEventMap[K]) => void, options?: AddEventListenerOptions) => {
      to.addEventListener(type, f as EventListener, options);
      this.undo.push(() => to.removeEventListener(type, f as EventListener, options));
    };
    listen(host, "pointerdown", (e) => this.down(e));
    listen(host, "pointermove", (e) => this.hover(e));
    listen(host, "dblclick", (e) => {
      if (!this.hit(e)) this.face(this.side());
    });
    listen(window, "pointermove", (e) => this.move(e));
    listen(window, "pointerup", (e) => this.up(e));
    listen(window, "pointercancel", () => this.cancel());
    listen(window, "blur", () => this.cancel());
    listen(host, "wheel", (e) => this.wheel(e), { passive: false });
    listen(box.handle, "pointerdown", (e) => this.grab(e));
    s.onDrawn = () => this.outline();
    this.undo.push(() => (s.onDrawn = null));
  }

  stop() {
    this.settle();
    this.cancel();
    this.undo.forEach((f) => f());
  }

  // What the page's buttons and keys do.

  side = (): Side => this.s.turn?.side() ?? "front";

  face(side: Side, keepZoom = false) {
    this.s.turn?.face(side, keepZoom);
    wake();
    this.sayside();
  }

  nearer(by: number) {
    this.s.turn?.nearer(by);
    wake();
  }

  /** The picked sticker as it is now, also halfway through a change. */
  current(): Sticker | null {
    const { live } = this.s;
    if (live && live.id === this.picked) return live;
    return lookOn().stickers.find((x) => x.id === this.picked) ?? null;
  }

  pick(id: string | null, show = false) {
    if (id !== this.picked) {
      this.settle();
      this.picked = id;
      this.drawnAs = null;
    }
    const s = this.current();
    this.tell.picked(s);
    if (show && s && s.side !== this.side()) this.face(s.side);
    wake();
  }

  /** Changes the picked sticker; saved once the changes stop. */
  change(patch: Partial<Sticker>) {
    const s = this.current();
    if (!s || this.drag) return;
    this.show(this.tidy({ ...s, ...patch }));
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => this.settle(), SETTLE);
  }

  /** Moves the picked one by this much as it's seen, in millimetres. */
  nudge(right: number, up: number) {
    const s = this.current();
    if (s) this.change({ x: s.x + right * outwards(s.side), z: s.z - up });
  }

  /** Saves what `change` did. */
  settle() {
    clearTimeout(this.timer);
    if (!this.timer) return;
    this.timer = 0;
    const { live } = this.s;
    if (live && !this.drag) this.save(live);
  }

  /** Puts a new sticker on the side that's shown, where there's the most room. */
  add(s: Omit<Sticker, "side" | "x" | "z">, at?: { clientX: number; clientY: number }) {
    const side = this.side();
    const skin = this.skin();
    if (!skin || lookOn().stickers.length >= MOST) return;
    const spot = (at && this.under(at, side, null)) ?? this.room(side, skin);
    this.save(this.tidy({ ...s, side, ...spot }));
    this.pick(s.id);
  }

  /** The same, carried onto the controller with the pointer. */
  carry(s: Omit<Sticker, "side" | "x" | "z">) {
    if (!this.skin() || lookOn().stickers.length >= MOST) return;
    this.pick(null);
    this.drag = { is: "new", from: { ...s, side: this.side(), x: 0, z: 0 } };
  }

  carrying = () => this.drag?.is === "new";

  // The pointer.

  private skin(): Skin | null {
    return this.s.model && this.s.stickers ? this.s.stickers.ready() : null;
  }

  /** The line of sight through a spot of the picture, on the model's own scale. */
  private ray(e: { clientX: number; clientY: number }): THREE.Ray {
    const r = this.host.getBoundingClientRect();
    const at = new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1, 1 - ((e.clientY - r.top) / r.height) * 2);
    const caster = new THREE.Raycaster();
    const { group } = this.s.model!;
    group.updateWorldMatrix(true, false);
    caster.setFromCamera(at, this.s.camera);
    return caster.ray.applyMatrix4(group.matrixWorld.clone().invert());
  }

  /** The free spot under the pointer. Past the controller's edge: the nearest to it, as seen from
   *  `last`, or null without one. */
  private under(e: { clientX: number; clientY: number }, side: Side, last: Sticker | null, dx = 0, dz = 0): { x: number; z: number } | null {
    const skin = this.skin();
    if (!skin) return null;
    const ray = this.ray(e);
    let p = cast(skin[side], side, ray);
    if (!p && last) {
      const f = frameOf(skin, last);
      p = ray.intersectPlane(new THREE.Plane().setFromNormalAndCoplanarPoint(f.out, f.at), new THREE.Vector3());
    }
    return p && nearestFree(skin[side], p.x + dx, p.z + dz);
  }

  /** The sticker at a spot of the picture, the topmost first. */
  private hit(e: { clientX: number; clientY: number }): { s: Sticker; x: number; z: number } | null {
    const skin = this.skin();
    const { stickers } = this.s;
    const all = lookOn().stickers.filter((s) => !this.locked || s.id === this.picked);
    if (!skin || !stickers || !all.length) return null;
    const ray = this.ray(e);
    const side = this.side();
    const p = cast(skin[side], side, ray);
    if (!p) return null;
    const on = (s: Sticker, exact: boolean) => {
      const f = frameOf(skin, s);
      const d = p.clone().sub(f.at);
      const u = d.dot(f.right) / s.size;
      const v = -d.dot(f.up) / s.size;
      const art = stickers.art(s);
      return exact ? !!art?.solid(u + 0.5, v + 0.5) : Math.abs(u) <= (art?.w ?? 1) / 2 && Math.abs(v) <= (art?.h ?? 1) / 2;
    };
    const here = all.filter((s) => s.side === side).reverse();
    // Its own shape first, so that one shows through another's empty corner; then its box.
    const s = here.find((x) => on(x, true)) ?? here.find((x) => on(x, false));
    return s ? { s, x: p.x, z: p.z } : null;
  }

  private down(e: PointerEvent) {
    if (e.button !== 0 || this.drag || !this.s.turn) return;
    this.settle();
    const hit = this.hit(e);
    if (hit) {
      this.pick(hit.s.id);
      this.drag = { is: "move", x: e.clientX, y: e.clientY, moved: false, dx: hit.s.x - hit.x, dz: hit.s.z - hit.z, from: hit.s };
    } else this.drag = { is: "turn", x: e.clientX, y: e.clientY, moved: false };
    this.host.setPointerCapture(e.pointerId);
    this.host.classList.add("holding");
  }

  /** The handle turns the picked one and changes its size. */
  private grab(e: PointerEvent) {
    e.stopPropagation();
    e.preventDefault();
    this.settle();
    const s = this.current();
    const c = s && this.onScreen(s);
    if (!s || !c || e.button !== 0) return;
    const r = this.host.getBoundingClientRect();
    const [x, y] = [e.clientX - r.left - c.x, e.clientY - r.top - c.y];
    this.drag = { is: "handle", from: s, angle: Math.atan2(y, x), far: Math.max(8, Math.hypot(x, y)) };
    this.host.classList.add("holding");
  }

  private hover(e: PointerEvent) {
    if (!this.drag && !e.buttons) this.host.classList.toggle("over", !!this.hit(e));
  }

  private move(e: PointerEvent) {
    const d = this.drag;
    if (!d) return;
    // Here and not while drawing: another size empties the picture.
    if (this.slow === MANY) {
      this.slow = COARSE;
      this.pixels(0.75);
    }
    if (d.is === "turn" || d.is === "move") {
      if (!d.moved && Math.hypot(e.clientX - d.x, e.clientY - d.y) < SLACK) return;
      d.moved = true;
    }
    if (d.is === "turn") {
      const z = this.s.turn?.near ? 0.5 : 1;
      this.s.turn?.drag((e.clientX - d.x) * z, (e.clientY - d.y) * z);
      [d.x, d.y] = [e.clientX, e.clientY];
      this.sayside();
      wake();
    } else if (d.is === "move") {
      const last = this.s.live ?? d.from;
      const to = this.under(e, last.side, last, d.dx, d.dz);
      if (to) this.show({ ...last, ...to });
    } else if (d.is === "new") {
      const r = this.host.getBoundingClientRect();
      const over = e.clientX > r.left && e.clientX < r.right && e.clientY > r.top && e.clientY < r.bottom;
      const to = over ? this.under(e, d.from.side, this.s.live) : null;
      this.s.live = to ? { ...d.from, ...to } : null;
      wake();
    } else {
      const c = this.onScreen(d.from);
      const r = this.host.getBoundingClientRect();
      if (!c) return;
      const [x, y] = [e.clientX - r.left - c.x, e.clientY - r.top - c.y];
      let turn = d.from.turn + ((Math.atan2(y, x) - d.angle) * 180) / Math.PI;
      // It clicks into place when it's nearly straight.
      const straight = Math.round(turn / 90) * 90;
      if (!e.shiftKey && Math.abs(turn - straight) < 4) turn = straight;
      this.show(this.tidy({ ...d.from, turn, size: (d.from.size * Math.hypot(x, y)) / d.far }));
    }
  }

  private up(_e: PointerEvent) {
    const d = this.drag;
    if (!d) return;
    const { live } = this.s;
    this.letGo();
    if (d.is === "turn") {
      if (!d.moved) this.pick(null);
    } else if (live) {
      this.save(live);
      if (d.is === "new") this.pick(live.id);
    }
  }

  /** Back to how it was before the drag. Returns whether there was one. */
  cancel(): boolean {
    if (!this.drag) return false;
    this.letGo();
    this.s.live = null;
    this.drawnAs = null;
    this.tell.picked(this.current());
    wake();
    return true;
  }

  private letGo() {
    this.drag = null;
    this.host.classList.remove("holding");
    if (this.slow === COARSE) this.pixels(Math.min(devicePixelRatio || 1, 2));
    this.slow = 0;
    wake();
  }

  private wheel(e: WheelEvent) {
    e.preventDefault();
    const r = this.host.getBoundingClientRect();
    const by = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
    this.s.turn?.nearer(Math.exp(-by * (e.ctrlKey ? 0.01 : 0.002)), (e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height);
    wake();
  }

  // What's shown and saved.

  private tidy(s: Sticker): Sticker {
    const skin = this.skin();
    const free = skin ? nearestFree(skin[s.side], s.x, s.z) : s;
    const turn = ((((s.turn + 180) % 360) + 360) % 360) - 180;
    return { ...s, ...free, turn, size: THREE.MathUtils.clamp(s.size, SMALLEST, BIGGEST) };
  }

  private show(s: Sticker) {
    this.s.live = s;
    this.tell.picked(s);
    wake();
  }

  private save(s: Sticker) {
    this.s.live = null;
    const round = (v: number) => Math.round(v * 100) / 100;
    const now = { ...s, x: round(s.x), z: round(s.z), size: round(s.size), turn: round(s.turn) };
    changeLook((l) => {
      const was = l.stickers.find((x) => x.id === s.id);
      if (was && JSON.stringify(was) === JSON.stringify(now)) return l;
      return { ...l, stickers: was ? l.stickers.map((x) => (x === was ? now : x)) : [...l.stickers, now] };
    });
    wake();
  }

  /** The free spot of a side that's furthest from its stickers, near the grips first. */
  private room(side: Side, skin: Skin): { x: number; z: number } {
    const others = lookOn().stickers.filter((s) => s.side === side);
    const o = outwards(side);
    const spots = [[-56, 22], [56, 22], [-66, -8], [66, -8], [0, 22], [-60, 48], [60, 48], [-34, 12], [34, 12], [0, 0], [-30, -20], [30, -20], [0, -38]].map(([x, z]) => nearestFree(skin[side], x * o, z));
    const alone = (p: { x: number; z: number }) => Math.min(36, ...others.map((s) => Math.hypot(s.x - p.x, s.z - p.z)));
    return spots.reduce((best, p) => (alone(p) > alone(best) + 1 ? p : best));
  }

  private sayside() {
    const now = this.side();
    if (now !== this.sideShown) this.tell.side((this.sideShown = now));
  }

  /** A point of the model on the picture (px). */
  private pixel(p: THREE.Vector3): { x: number; y: number } {
    const v = p.clone().applyMatrix4(this.s.model!.group.matrixWorld).project(this.s.camera);
    return { x: ((v.x + 1) / 2) * this.host.clientWidth, y: ((1 - v.y) / 2) * this.host.clientHeight };
  }

  private onScreen(s: Sticker) {
    const skin = this.skin();
    return skin && this.pixel(frameOf(skin, s).at);
  }

  private pixels(ratio: number) {
    this.s.renderer.setPixelRatio(ratio);
  }

  /** After each frame: the outline and the handle follow the picked sticker. */
  private outline() {
    this.watchSpeed();
    const { path, handle } = this.box;
    const s = this.current();
    const skin = s && this.skin();
    const e = this.s.model?.group.matrixWorld.elements;
    const { view } = this.s.camera;
    const key = s && e ? JSON.stringify([s, e.map((v) => v.toFixed(3)), view, this.host.clientWidth, this.host.clientHeight, !!this.s.stickers?.art(s)]) : "";
    if (key === this.drawnAs) return;
    this.drawnAs = key;
    const hide = () => {
      path.setAttribute("d", "");
      handle.style.visibility = "hidden";
    };
    if (!s || !skin) return hide();
    const f = frameOf(skin, s);
    const { group } = this.s.model!;
    const eye = this.s.camera.position.clone().applyMatrix4(group.matrixWorld.clone().invert());
    if (eye.sub(f.at).dot(f.out) <= 0) return hide();
    const art = this.s.stickers?.art(s);
    const gap = 1.2;
    const [w, h] = [(s.size * (art?.w ?? 1)) / 2 + gap, (s.size * (art?.h ?? 1)) / 2 + gap];
    const map = skin[s.side];
    const down = f.out.clone().negate();
    const onShell = (u: number, v: number) => {
      const flat = f.at.clone().addScaledVector(f.right, u).addScaledVector(f.up, v);
      const p = cast(map, s.side, new THREE.Ray(flat.clone().addScaledVector(f.out, 200), down));
      return p && p.distanceTo(flat) < s.size ? p : null;
    };
    // Points along its edge, laid on the shell as the sticker is; where it hangs over the shell's
    // edge, the last spot that's still on it.
    const edge = (u: number, v: number) => {
      const p = onShell(u, v);
      if (p) return this.pixel(p);
      let [on, off, last] = [0, 1, f.at];
      for (let i = 0; i < 6; i++) {
        const t = (on + off) / 2;
        const q = onShell(u * t, v * t);
        if (q) [on, last] = [t, q];
        else off = t;
      }
      return this.pixel(last);
    };
    const corners = [[-w, h], [w, h], [w, -h], [-w, -h]];
    const N = 6;
    const points = corners.flatMap(([u, v], i) => {
      const [u2, v2] = corners[(i + 1) % 4];
      return Array.from({ length: N }, (_, k) => edge(u + ((u2 - u) * k) / N, v + ((v2 - v) * k) / N));
    });
    path.setAttribute("d", `M${points.map((p) => `${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join("L")}Z`);
    const corner = points[2 * N];
    handle.style.visibility = "visible";
    handle.style.transform = `translate(${corner.x}px, ${corner.y}px)`;
  }

  /** On a computer that can't keep up while something is dragged, it's drawn coarser until it's let
   *  go. */
  private watchSpeed() {
    const now = performance.now();
    const took = (now - this.lastFrame) / 1000;
    this.lastFrame = now;
    if (!this.drag || took > 0.5 || this.slow >= MANY) return;
    this.slow = took > SLOW ? this.slow + 1 : Math.max(0, this.slow - 1);
  }
}
