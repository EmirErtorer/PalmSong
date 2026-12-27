// The 3D controller itself: the scene, and what moves in it. See Controller3D.tsx.
import * as THREE from "three";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { wake } from "../../lib/frames";
import { feltMode } from "../../lib/listen";
import { contrast } from "../../lib/colour";
import { calm } from "../../lib/motion";
import { getState, meters } from "../../lib/store";
import { lookOn, type Look, type Paint, type Sticker } from "../../lib/looks";
import { paintOf } from "./bodyColours";
import { PARTS, TOUCH_TRAIL, buildController, type ControllerModel } from "./build";
import { lightOf } from "./light";
import { loadControllerModel } from "./loadModel";
import { Stickers } from "./stickers";
import { Turn } from "./turn";

/** How the controller sits when there's no motion data: held in front of
 * you, face tilted towards you. */
const HELD = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), (34 * Math.PI) / 180);
/** Camera elevation above the table, so a held controller faces you. */
const ELEVATION = (32 * Math.PI) / 180;
const FOV = 24;
/** The room over and under it on its own page (px). */
const OVER = 62;
const UNDER = 22;
/** The still view: face square on to the camera, so every button shows. */
const FACE_ON = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), Math.PI / 2 - ELEVATION);
/** How far a full stick push tilts the stick, and a full pull swings the
 * trigger, in radians. */
const STICK_TILT = 0.3;
const TRIGGER_SWING = 0.35;

export type Scene = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  pivot: THREE.Group;
  /** Null until the model file has loaded (or the fallback is built). */
  model: ControllerModel | null;
  shown: THREE.Quaternion;
  yaw: THREE.Quaternion;
  drumPrev: number;
  ringAge: number;
  kick: number;
  colours: { at: number; voice: string; inst: string; bass: string; drums: string; ink: string; hits: string; accent: string };
  /** The look it wears, and what that comes to: its colours (see `paintOf`). */
  look: Look | null;
  body: { paint: Paint; own: boolean } | null;
  /** A body colour to show instead of the look's (the lab). */
  bodyOverride: string | null;
  /** Shown instead of the look that's on. */
  wears: Look | null;
  stickers: Stickers | null;
  /** The sticker that's being moved. */
  live: Sticker | null;
  /** Set while the person turns it, on its own page. It ignores the real one's motion then, and
   *  shows the vibration only with `feel`. */
  turn: Turn | null;
  feel: boolean;
  /** Told after every frame that's drawn. */
  onDrawn: (() => void) | null;
  /** Seconds left of the pulses that show how it feels without any music. */
  demo: number;
  /** How much is going on in the music, for the light. */
  energy: number;
  /** Frozen face-on, ignoring motion and the shake. */
  still: boolean;
  /** Smoothed press per part, so presses ease in and out. */
  press: number[];
  /** Recent touchpad points per finger (model x, z and age in seconds),
   * newest first. */
  trails: { x: number; z: number; age: number }[][];
  /** Where it's shown now; null while it waits for the next page. */
  host: HTMLElement | null;
  fit: () => void;
};

/** Heading of a pose around the vertical, from where its front points. */
function yawOf(q: THREE.Quaternion) {
  const f = new THREE.Vector3(0, 0, -1).applyQuaternion(q);
  return Math.atan2(-f.x, -f.z);
}

/** Everything but the model. It stays for the window's life, see `show`. */
function createScene(): Scene {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "low-power" });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.domElement.className = "controller-3d-canvas";

  const scene = new THREE.Scene();
  const reflections = () => {
    const pmrem = new THREE.PMREMGenerator(renderer);
    scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    pmrem.dispose();
  };
  reflections();
  scene.environmentIntensity = 0.55;

  const key = new THREE.DirectionalLight("#ffffff", 1.7);
  key.position.set(-120, 260, 200);
  const rim = new THREE.DirectionalLight("#ffd6e2", 0.7);
  rim.position.set(220, 80, -200);
  const fill = new THREE.HemisphereLight("#ffffff", "#2a1418", 0.5);
  scene.add(key, rim, fill);

  const camera = new THREE.PerspectiveCamera(FOV, 1, 10, 4000);
  const pivot = new THREE.Group();
  scene.add(pivot);

  const s: Scene = {
    renderer,
    scene,
    camera,
    pivot,
    model: null,
    shown: HELD.clone(),
    yaw: new THREE.Quaternion(),
    drumPrev: 0,
    ringAge: 9,
    kick: 0,
    colours: { at: -1e9, voice: "", inst: "", bass: "", drums: "", ink: "", hits: "", accent: "" },
    look: null,
    body: null,
    bodyOverride: null,
    wears: null,
    stickers: null,
    live: null,
    turn: null,
    feel: false,
    onDrawn: null,
    demo: 0,
    energy: 0,
    still: false,
    press: new Array(PARTS).fill(0),
    trails: [[], []],
    host: null,
    fit: () => {
      if (!s.host) return;
      const w = s.host.clientWidth || 1;
      const h = s.host.clientHeight || 1;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      // Fit about 215 x 165 mm, leaving room for the readouts and labels.
      const t = Math.tan((FOV * Math.PI) / 360);
      let [high, wide, middle] = [92, 112, -4];
      if (s.turn) {
        // On its own page it's as big as fits under the buttons over it: 113 mm of it.
        const mm = 113 / Math.max(120, h - OVER - UNDER);
        [high, wide, middle] = [(h * mm) / 2, 90, 7 + ((OVER - UNDER) / 2) * mm];
      } else if (document.documentElement.classList.contains("panel")) {
        // The menu-bar panel: no labels beside it, and its buttons are under it.
        [high, wide, middle] = [67, 94, 3];
      }
      const d = Math.max(high / t, wide / (t * camera.aspect));
      camera.position.set(0, Math.sin(ELEVATION) * d, Math.cos(ELEVATION) * d);
      camera.lookAt(0, middle, 0);
      camera.updateProjectionMatrix();
      wake();
    },
  };
  // The graphics driver started over, and the model's pictures went with it.
  renderer.domElement.addEventListener("webglcontextrestored", () => {
    dropModel(s);
    reflections();
    look(s);
  });
  return s;
}

/** A moment in which the page has nothing to do, or the next frame where the browser can't tell.
 *  With someone waiting for the model, it isn't waited for long. */
const quiet = (s: Scene) => new Promise<void>((r) => ("requestIdleCallback" in window ? requestIdleCallback(() => r(), { timeout: s.host ? 20 : 300 }) : setTimeout(r, s.host ? 4 : 30)));

/** The ready-made model if it's there, otherwise the procedural one. Its shaders and textures get
 *  ready one by one, so that the page never waits for all of them. */
async function addModel(s: Scene) {
  const model = (await loadControllerModel()) ?? buildController();
  // Turn about the controller's middle, not the top of its face.
  model.group.position.set(0, 8, -2);
  const textures = new Set<THREE.Texture>();
  model.group.traverse((o) => {
    const of = (o as THREE.Mesh).material;
    for (const m of of ? [of].flat() : []) for (const v of Object.values(m)) if (v instanceof THREE.Texture) textures.add(v);
  });
  for (const t of textures) {
    await quiet(s);
    s.renderer.initTexture(t);
  }
  // The graphics card has them now; the page's own copies are 16 MB each.
  for (const { source } of textures) {
    if (source.data instanceof ImageBitmap) source.data.close();
    source.data = null;
  }
  await quiet(s);
  const stickers = new Stickers(s.renderer, model.uniforms, model.skin);
  if (s.turn) stickers.edit(true);
  s.stickers = stickers;
  await s.renderer.compileAsync(model.group, s.camera, s.scene);
  s.pivot.add(model.group);
  s.model = model;
  s.colours.at = -1e9;
  wake();
}

/** The one the window keeps: building it takes a while, so pages hand it on. */
let kept: Scene | null = null;

/** How long the model stays once nobody sees it (ms): it takes 100 MB or more. */
const UNSEEN = 180_000;
let loading = false;
let resting = 0;

/** Gets the model if it's missing, and lets it go when it hasn't been on screen for a while. */
function look(s: Scene) {
  clearTimeout(resting);
  if (!s.host || document.hidden) resting = window.setTimeout(() => dropModel(s), UNSEEN);
  else if (!s.model) addSoon(s);
}

function addSoon(s: Scene) {
  if (loading) return;
  loading = true;
  void addModel(s).finally(() => {
    loading = false;
    look(s);
  });
}

function dropModel(s: Scene) {
  s.model?.dispose();
  s.stickers?.dispose();
  s.stickers = null;
  s.pivot.clear();
  s.model = null;
}

/** Builds it ahead, before a page asks. */
export function prepare(): Scene {
  if (!kept) {
    const s = (kept = createScene());
    addSoon(s);
    document.addEventListener("visibilitychange", () => look(s));
  }
  return kept;
}

/** Shows the controller in `host`; `stop` takes it out again. */
export function show(host: HTMLElement): { scene: Scene; stop: () => void } {
  const s = prepare();
  s.host = host;
  host.appendChild(s.renderer.domElement);
  const ro = new ResizeObserver(s.fit);
  ro.observe(host);
  s.fit();
  look(s);
  return {
    scene: s,
    stop: () => {
      ro.disconnect();
      // Another page may have it already.
      if (s.host !== host) return;
      s.host = null;
      s.renderer.domElement.remove();
      look(s);
    },
  };
}

/** A light shell and the dark middle, for the drums' dots, which are on both. */
const SHELL = "#e9e6ea";
const CORE = "#1c1a1f";
/** The colour, or another one where it would hardly show. */
const seenOn = (on: string, colour: string, other: string) => (!colour || contrast(colour, on) < 1.7 ? other : colour);

function readColours(s: Scene, now: number) {
  if (now - s.colours.at < 1000) return;
  const css = getComputedStyle(document.documentElement);
  const v = (n: string) => css.getPropertyValue(n).trim();
  s.body = paintOf(s.bodyOverride ?? s.look?.colour ?? "match", getState().device?.colour?.code);
  const [drums, ink] = [seenOn(CORE, v("--pad-drums"), "#f4ecea"), seenOn(SHELL, v("--pad-drums"), "#2a1216")];
  s.colours = { at: now, voice: v("--pad-voice"), inst: v("--pad-inst"), bass: v("--pad-bass"), drums, ink, hits: s.body ? seenOn(s.body.paint.shell, drums, ink) : drums, accent: v("--accent") };
}

/** Paints the model in the look's colours. */
function applyBody(model: ControllerModel, { paint, own }: { paint: Paint; own: boolean }) {
  const U = model.uniforms;
  U.uTint.value = own ? 0 : 1;
  U.uShell.value.set(paint.shell);
  U.uCore.value.set(paint.centre);
  U.uWing.value.set(paint.shell);
  U.uWingCore.value.set(paint.centre);
  U.uButtons.value.set(paint.buttons);
  U.uBack.value.set(paint.back);
}

/** Shows two pulses a second in both hands, like the test on the real one. */
export function demo(s: Scene, secs: number) {
  s.demo = secs;
  wake();
}
function demoLevel(s: Scene, dt: number): number {
  const was = s.demo;
  s.demo = Math.max(0, was - dt);
  if (Math.ceil(was * 2) !== Math.ceil(s.demo * 2)) s.ringAge = 0;
  const since = 1 - ((s.demo * 2) % 1);
  return s.demo ? Math.exp(-since * 2.6) : 0;
}

/** Pose from the controller: the sensor quaternion (w, x, y, z) with the
 * re-centred heading. */
function livePose(s: Scene, o: readonly number[]) {
  const q = new THREE.Quaternion(o[1], o[2], o[3], o[0]);
  return s.yaw.clone().multiply(q);
}

export function frame(s: Scene, dt: number, now: number, live: boolean) {
  const model = s.model;
  if (!model) return;
  const st = getState();
  const look = s.wears ?? lookOn(st);
  if (look !== s.look) {
    s.look = look;
    s.colours.at = -1e9;
  }
  readColours(s, now);
  s.stickers?.want(look.stickers, s.live);
  s.stickers?.update();
  const connected = live || !!st.device?.connected;
  const o = meters.raw.orient;
  if (s.turn && s.host) s.turn.step(dt, s.camera, s.host.clientWidth || 1, s.host.clientHeight || 1);
  const target = s.turn ? FACE_ON.clone().multiply(s.turn.rotation()) : s.still ? FACE_ON : connected && o && o.length === 4 ? livePose(s, o) : HELD;
  // Ease towards the pose a touch to hide the gap between meter frames.
  s.shown.slerp(target, 1 - Math.exp(-dt / 0.025));

  const m = meters.smooth;
  const sounding = live || st.player?.state === "playing";
  const playing = sounding && (!s.turn || s.feel);
  const song = feltMode(st) === "song";
  const hand = st.settings?.params.song?.melody_hand ?? "right";
  const c = s.colours;
  const melody = m.instrument > m.voice * 1.2 ? c.inst : c.voice;
  const U = model.uniforms;
  if (s.body) applyBody(model, s.body);
  // With both hands carrying everything, each shows whichever is stronger. A part alone is in both.
  const focus = st.settings?.params.song?.focus ?? "all";
  const alone = { all: null, voice: c.voice, instrument: c.inst, bass: c.bass, drums: c.hits }[focus];
  const both = alone ?? (m.voice + m.instrument >= m.bass * 0.8 ? melody : c.bass);
  U.uColL.value.set(!song ? c.bass : hand === "both" || alone ? both : hand === "left" ? melody : c.bass);
  U.uColR.value.set(!song ? c.bass : hand === "both" || alone ? both : hand === "right" ? melody : c.bass);
  U.uDrumLight.value.set(c.drums);
  U.uDrumDark.value.set(c.ink);
  const level = (x: number) => (playing ? Math.min(1, x * 1.7) : 0);
  const pulse = s.demo > 0 ? demoLevel(s, dt) : 0;
  U.uHandL.value.z = pulse || level(m.out_l);
  U.uHandR.value.z = pulse || level(m.out_r);

  // A ring runs out from both actuators on each drum hit.
  const drum = playing ? (song ? meters.raw.drums : meters.raw.kick) : 0;
  s.ringAge += dt;
  if (drum > 0.16 && drum > s.drumPrev + 0.08 && s.ringAge > 0.11) {
    s.ringAge = 0;
    s.kick = Math.min(1, drum * 2);
  }
  s.drumPrev = drum;
  U.uHandL.value.w = s.ringAge;
  U.uHandR.value.w = s.ringAge;

  // A small shake with the haptics' strength, a bigger one on drum hits.
  s.kick *= Math.exp(-dt / 0.06);
  const amp = (playing || s.demo > 0) && !s.still && !calm.matches ? 0.22 * Math.max(U.uHandL.value.z, U.uHandR.value.z) + 0.9 * s.kick : 0;
  s.pivot.position.set((Math.random() - 0.5) * amp, (Math.random() - 0.5) * amp, (Math.random() - 0.5) * amp * 0.5);
  s.pivot.quaternion.copy(s.shown);

  showControls(s, model, dt, connected);

  s.energy += (Math.max(m.out_l, m.out_r) - s.energy) * Math.min(1, dt / 0.25);
  const lights = st.settings?.lights;
  for (const m of model.lightbar) {
    const bright = lights ? lightOf(lights, sounding ? s.energy : null, m.emissive) : 0;
    m.emissiveIntensity = (connected || s.turn ? 1.2 * bright : 0.35 * bright) + 0.9 * s.kick * Math.min(1, bright);
  }
  if (model.playerLed) model.playerLed.emissiveIntensity = connected ? 0.9 : 0;
  s.renderer.render(s.scene, s.camera);
  s.onDrawn?.();
}

/** Lets the person turn it, or gives it back to the real one's motion. */
export function turnByHand(s: Scene, on: boolean) {
  if (on === !!s.turn) return;
  s.turn = on ? new Turn() : null;
  s.camera.clearViewOffset();
  s.stickers?.edit(on);
  s.live = null;
  s.feel = false;
  s.demo = 0;
  s.fit();
}

const X = new THREE.Vector3(1, 0, 0);
const tmpQ = new THREE.Quaternion();
const tmpM = new THREE.Matrix4();

/** No button, and the D-pad in its middle. */
const NONE_HELD = 8 << 16;

/** Move the model's controls with the real ones: buttons (bit i is part
 * i + 1, the D-pad hat parts 16..19), sticks and triggers. */
function showControls(s: Scene, model: ControllerModel, dt: number, connected: boolean) {
  const r = meters.raw;
  const held = connected ? (r.buttons ?? NONE_HELD) : NONE_HELD;
  const sticks = connected && r.sticks ? r.sticks : [0, 0, 0, 0];
  const trig = connected && r.triggers ? r.triggers : [0, 0];
  const hat = (held >> 16) & 0xf;
  const target = new Array(PARTS).fill(0);
  for (let i = 0; i < 15; i++) if (held & (1 << i)) target[i + 1] = 1;
  // The hat's eight directions light one or two arrows.
  if (hat < 8) {
    if (hat === 7 || hat <= 1) target[16] = 1;
    if (hat >= 1 && hat <= 3) target[17] = 1;
    if (hat >= 3 && hat <= 5) target[18] = 1;
    if (hat >= 5 && hat <= 7) target[19] = 1;
  }
  target[7] = trig[0];
  target[8] = trig[1];
  const k = 1 - Math.exp(-dt / 0.03);
  const U = model.uniforms;
  for (let i = 1; i < PARTS; i++) {
    s.press[i] += (target[i] - s.press[i]) * k;
    U.uPress.value[i] = s.press[i];
  }
  // A clicked stick sinks; a pushed one glows a little with its tilt.
  U.uStickDown.value.set(s.press[11], s.press[12]);
  for (let j = 0; j < 2; j++) {
    const sx = sticks[j * 2];
    const sy = sticks[j * 2 + 1];
    const mag = Math.min(1, Math.hypot(sx, sy));
    U.uPress.value[11 + j] = Math.max(s.press[11 + j], (mag > 0.15 ? mag : 0) * 0.5);
    // Tilt towards the push: right moves the cap +x, up moves it -z.
    const axis = new THREE.Vector3(-sy, 0, -sx);
    if (axis.lengthSq() > 1e-6) tmpQ.setFromAxisAngle(axis.normalize(), STICK_TILT * mag);
    else tmpQ.identity();
    U.uStick.value[j].setFromMatrix4(tmpM.makeRotationFromQuaternion(tmpQ));
    // Pulling a trigger swings its foot in towards the hand.
    tmpQ.setFromAxisAngle(X, -TRIGGER_SWING * s.press[7 + j]);
    U.uTrig.value[j].setFromMatrix4(tmpM.makeRotationFromQuaternion(tmpQ));
  }
  U.uPressGlow.value.set(s.colours.accent || "#ff3d7f");
  showTouch(s, model, dt, connected);
}

/** How long a swipe's trail lasts, and how far apart its points are. */
const TRAIL_SECS = 0.28;
const TRAIL_STEP = 0.035;

/** Fingers on the touchpad: a spot under each, and a short fading trail
 * behind a moving one. */
function showTouch(s: Scene, model: ControllerModel, dt: number, connected: boolean) {
  const t = connected ? meters.raw.touch : undefined;
  const box = model.uniforms.uPadBox.value;
  const out = model.uniforms.uTouch.value;
  for (let f = 0; f < 2; f++) {
    const trail = s.trails[f];
    for (const p of trail) p.age += dt;
    const u = t?.[f * 2] ?? -1;
    const v = t?.[f * 2 + 1] ?? -1;
    if (u >= 0 && v >= 0) {
      // The pad narrows towards you (about 64 mm across at the far edge,
      // 50 mm at the near one), so a finger at the edge stays on it.
      const half = ((box.y - box.x) / 2) * (1 - 0.13 * v - 0.08 * v ** 4) - 1;
      const x = (box.x + box.y) / 2 + (u * 2 - 1) * half;
      const z = box.z + v * (box.w - box.z);
      // Keep the newest point on the finger; start a new one every step.
      if (trail.length === 0 || trail[0].age >= TRAIL_STEP) trail.unshift({ x, z, age: 0 });
      else Object.assign(trail[0], { x, z });
    }
    const down = u >= 0;
    while (trail.length > TOUCH_TRAIL || (trail.length && trail[trail.length - 1].age > TRAIL_SECS)) trail.pop();
    for (let i = 0; i < TOUCH_TRAIL; i++) {
      const p = trail[i];
      const strength = !p ? 0 : i === 0 && down ? 1 : Math.max(0, 1 - p.age / TRAIL_SECS) * 0.75;
      out[f * TOUCH_TRAIL + i].set(p?.x ?? 0, p?.z ?? 0, strength);
    }
  }
}

/** Make the controller's current heading straight ahead. */
export function recentre(s: Scene | null) {
  if (!s) return;
  const o = meters.raw.orient;
  const q = new THREE.Quaternion(o[1], o[2], o[3], o[0]);
  s.yaw.setFromAxisAngle(new THREE.Vector3(0, 1, 0), -yawOf(q));
}
