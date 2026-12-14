// The controller on the stage, in 3D: it turns and tilts with the real one
// (from its gyro and accelerometer), and shows what each hand feels as dots
// spreading through that grip from its actuator, in the colour of the layer
// it carries, with rings running out on drum hits. Strong haptics give it a
// small shake. It takes the real controller's body colour when the
// controller reports one, and every button, stick and trigger moves (and
// glows) as you press it. "Hold still" freezes it face-on.
import { useEffect, useRef, useState, type ReactNode } from "react";
import * as THREE from "three";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { feltMode } from "../lib/listen";
import { getState, meters, useStore } from "../lib/store";
import { BODY_COLOURS, bodyColourCode } from "./controller/bodyColours";
import { COLOURS, PARTS, TOUCH_TRAIL, buildController, type ControllerModel } from "./controller/build";
import { loadControllerModel } from "./controller/loadModel";
import { useFrame } from "./Controls";

/** How the controller sits when there's no motion data: held in front of
 * you, face tilted towards you. */
const HELD = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), (34 * Math.PI) / 180);
/** Camera elevation above the table, so a held controller faces you. */
const ELEVATION = (32 * Math.PI) / 180;
const FOV = 24;
/** The still view: face square on to the camera, so every button shows. */
const FACE_ON = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), Math.PI / 2 - ELEVATION);
const STILL_KEY = "palmsong.controllerStill";
/** How far a full stick push tilts the stick, and a full pull swings the
 * trigger, in radians. */
const STICK_TILT = 0.3;
const TRIGGER_SWING = 0.35;

type Scene = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  pivot: THREE.Group;
  /** Null until the model file has loaded (or the fallback is built). */
  model: ControllerModel | null;
  disposed: boolean;
  shown: THREE.Quaternion;
  yaw: THREE.Quaternion;
  drumPrev: number;
  ringAge: number;
  kick: number;
  colours: { at: number; voice: string; inst: string; bass: string; drums: string; ink: string; accent: string; body: string | null };
  /** A body colour code to show instead of the controller's (the lab). */
  bodyOverride: string | null;
  /** Frozen face-on, ignoring motion and the shake. */
  still: boolean;
  /** Smoothed press per part, so presses ease in and out. */
  press: number[];
  /** Recent touchpad points per finger (model x, z and age in seconds),
   * newest first. */
  trails: { x: number; z: number; age: number }[][];
  dispose: () => void;
};

/** Heading of a pose around the vertical, from where its front points. */
function yawOf(q: THREE.Quaternion) {
  const f = new THREE.Vector3(0, 0, -1).applyQuaternion(q);
  return Math.atan2(-f.x, -f.z);
}

function createScene(host: HTMLDivElement): Scene {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "low-power" });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.domElement.className = "controller-3d-canvas";
  host.appendChild(renderer.domElement);

  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  const env = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  scene.environment = env;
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
    disposed: false,
    shown: HELD.clone(),
    yaw: new THREE.Quaternion(),
    drumPrev: 0,
    ringAge: 9,
    kick: 0,
    colours: { at: -1e9, voice: "", inst: "", bass: "", drums: "", ink: "", accent: "", body: null },
    bodyOverride: null,
    still: false,
    press: new Array(PARTS).fill(0),
    trails: [[], []],
    dispose: () => {
      ro.disconnect();
      s.disposed = true;
      s.model?.dispose();
      env.dispose();
      pmrem.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    },
  };

  const fit = () => {
    const w = host.clientWidth || 1;
    const h = host.clientHeight || 1;
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    // Fit about 215 x 165 mm, leaving room for the readouts and labels.
    const t = Math.tan((FOV * Math.PI) / 360);
    const d = Math.max(92 / t, 112 / (t * camera.aspect));
    camera.position.set(0, Math.sin(ELEVATION) * d, Math.cos(ELEVATION) * d);
    camera.lookAt(0, -4, 0);
    camera.updateProjectionMatrix();
  };
  const ro = new ResizeObserver(fit);
  ro.observe(host);
  fit();
  // The ready-made model if it's there, otherwise the procedural one.
  loadControllerModel().then((loaded) => {
    const model = loaded ?? buildController();
    if (s.disposed) return model.dispose();
    // Turn about the controller's middle, not the top of its face.
    model.group.position.set(0, 8, -2);
    pivot.add(model.group);
    s.model = model;
  });
  return s;
}

function readColours(s: Scene, now: number) {
  if (now - s.colours.at < 1000) return;
  const css = getComputedStyle(document.documentElement);
  const v = (n: string) => css.getPropertyValue(n).trim();
  const body = s.bodyOverride ?? bodyColourCode(getState().device?.colour?.code);
  s.colours = { at: now, voice: v("--c-voice"), inst: v("--c-inst"), bass: v("--c-bass"), drums: v("--c-drums"), ink: "#2a1216", accent: v("--accent"), body };
}

/** Paint the model in the controller's own colours (white is the model's
 * own look, so it needs no tint). */
function applyBody(model: ControllerModel, code: string | null) {
  const b = code && code !== "00" ? BODY_COLOURS[code] : undefined;
  const U = model.uniforms;
  U.uTint.value = b ? 1 : 0;
  U.uShell.value.set(b?.wing ?? COLOURS.shell);
  U.uCore.value.set(b?.core ?? COLOURS.core);
  if (b) {
    U.uWing.value.set(b.wing);
    U.uWingCore.value.set(b.core);
    U.uButtons.value.set(b.buttons);
    U.uBack.value.set(b.back ?? b.wing);
  }
}

/** Pose from the controller: the sensor quaternion (w, x, y, z) with the
 * re-centred heading. */
function livePose(s: Scene, o: readonly number[]) {
  const q = new THREE.Quaternion(o[1], o[2], o[3], o[0]);
  return s.yaw.clone().multiply(q);
}

function frame(s: Scene, dt: number, now: number, live: boolean) {
  const model = s.model;
  if (!model) return;
  readColours(s, now);
  const st = getState();
  const connected = live || !!st.device?.connected;
  const o = meters.raw.orient;
  const target = s.still ? FACE_ON : connected && o && o.length === 4 ? livePose(s, o) : HELD;
  // Ease towards the pose a touch to hide the gap between meter frames.
  s.shown.slerp(target, 1 - Math.exp(-dt / 0.025));

  const m = meters.smooth;
  const playing = live || st.player?.state === "playing";
  const song = feltMode(st) === "song";
  const hand = st.settings?.params.song?.melody_hand ?? "right";
  const c = s.colours;
  const melody = m.instrument > m.voice * 1.2 ? c.inst : c.voice;
  const U = model.uniforms;
  applyBody(model, c.body);
  // With both hands carrying everything, each shows whichever is stronger.
  const both = m.voice + m.instrument >= m.bass * 0.8 ? melody : c.bass;
  U.uColL.value.set(!song ? c.bass : hand === "both" ? both : hand === "left" ? melody : c.bass);
  U.uColR.value.set(!song ? c.bass : hand === "both" ? both : hand === "right" ? melody : c.bass);
  U.uDrumLight.value.set(c.drums);
  U.uDrumDark.value.set(c.ink);
  const level = (x: number) => (playing ? Math.min(1, x * 1.7) : 0);
  U.uHandL.value.z = level(m.out_l);
  U.uHandR.value.z = level(m.out_r);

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
  const amp = playing && !s.still && !calm.matches ? 0.22 * Math.max(U.uHandL.value.z, U.uHandR.value.z) + 0.9 * s.kick : 0;
  s.pivot.position.set((Math.random() - 0.5) * amp, (Math.random() - 0.5) * amp, (Math.random() - 0.5) * amp * 0.5);
  s.pivot.quaternion.copy(s.shown);

  showControls(s, model, dt, connected);

  for (const m of model.lightbar) {
    m.emissive.set(c.accent || "#ff3d7f");
    m.emissiveIntensity = connected ? 0.55 + 0.9 * s.kick : 0.12;
  }
  if (model.playerLed) model.playerLed.emissiveIntensity = connected ? 0.9 : 0;
  s.renderer.render(s.scene, s.camera);
}

const X = new THREE.Vector3(1, 0, 0);
const tmpQ = new THREE.Quaternion();
const tmpM = new THREE.Matrix4();

/** Move the model's controls with the real ones: buttons (bit i is part
 * i + 1, the D-pad hat parts 16..19), sticks and triggers. */
/** No button, and the D-pad in its middle. */
const NONE_HELD = 8 << 16;

/** macOS is set to reduce motion. */
const calm = matchMedia("(prefers-reduced-motion: reduce)");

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

export function Controller3D({ live = false, bodyColour = null, head = null }: { live?: boolean; bodyColour?: string | null; head?: ReactNode }) {
  const host = useRef<HTMLDivElement>(null);
  const scene = useRef<Scene | null>(null);
  useEffect(() => {
    const s = createScene(host.current!);
    scene.current = s;
    return () => {
      s.dispose();
      scene.current = null;
    };
  }, []);
  const [still, setStill] = useState(() => {
    try {
      return localStorage.getItem(STILL_KEY) === "1";
    } catch {
      return false;
    }
  });
  useEffect(() => {
    if (scene.current) scene.current.still = still;
    try {
      localStorage.setItem(STILL_KEY, still ? "1" : "0");
    } catch {
      /* the choice just won't be remembered */
    }
  }, [still]);
  useEffect(() => {
    if (!scene.current) return;
    scene.current.bodyOverride = bodyColour;
    scene.current.colours.at = -1e9;
  }, [bodyColour]);
  useFrame((dt, now) => {
    if (scene.current) frame(scene.current, dt, now, live);
  });
  const connected = useStore((st) => !!st.device?.connected) || live;
  return (
    <div ref={host} className="controller-3d" onDoubleClick={() => recentre(scene.current)}>
      {/* One row, top left: the link status (head) then the view tools, so
          the space around the controller stays free. */}
      <div className="controller-3d-tools">
        {head}
        <button
          className={still ? "on" : ""}
          aria-pressed={still}
          onClick={() => setStill((v) => !v)}
          title="Freeze the controller face-on instead of following its motion"
        >
          Hold still
        </button>
        {connected && !still && (
          <button onClick={() => recentre(scene.current)} title="Face the controller straight ahead (or double-click it)">
            Re-centre
          </button>
        )}
      </div>
    </div>
  );
}
