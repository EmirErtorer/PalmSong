// The controller on the stage, in 3D. It turns with the real one, shows what each hand feels as
// dots spreading through that grip in the layer's colour, with rings on drum hits, and shakes a
// little. It has the real one's body colour, and its buttons, sticks and triggers move as you
// press them. "Hold still" freezes it face-on.
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useFrame } from "../lib/frames";
import { useStore } from "../lib/store";
import type { Look } from "../lib/looks";
import type { Scene } from "./controller/scene";
import { tx } from "../i18n";

const STILL_KEY = "palmsong.controllerStill";

type Stage = typeof import("./controller/scene");
// Three.js is most of the app's code, so it only loads for this.
const load = () => import("./controller/scene");

/** Gets the controller ready before a page shows it. */
export const prepareController = () =>
  load()
    .then((m) => void m.prepare())
    // Said where it's shown.
    .catch(() => {});

export type Shown = Stage & { s: Scene };

/** Shows the controller in an element. Null until it's there; "failed" where 3D can't be drawn. */
export function useController(host: RefObject<HTMLElement | null>): Shown | "failed" | null {
  const [shown, setShown] = useState<Shown | "failed" | null>(null);
  useEffect(() => {
    let gone = false;
    let stop = () => {};
    load()
      .then((m) => {
        if (gone) return;
        const { scene, stop: out } = m.show(host.current!);
        stop = out;
        setShown({ ...m, s: scene });
      })
      .catch(() => gone || setShown("failed"));
    return () => {
      gone = true;
      stop();
    };
  }, [host]);
  return shown;
}

export const No3D = () => <div className="controller-3d-none muted">{tx("The controller can't be drawn in 3D on this computer.")}</div>;

export function Controller3D({ live = false, bodyColour = null, look = null, head = null }: { live?: boolean; bodyColour?: string | null; look?: Look | null; head?: ReactNode }) {
  const host = useRef<HTMLDivElement>(null);
  const shown = useController(host);
  const scene = shown === "failed" ? null : shown;
  const [still, setStill] = useState(() => {
    try {
      return localStorage.getItem(STILL_KEY) === "1";
    } catch {
      return false;
    }
  });
  useEffect(() => {
    if (scene) scene.s.still = still;
    try {
      localStorage.setItem(STILL_KEY, still ? "1" : "0");
    } catch {
      /* the choice just won't be remembered */
    }
  }, [still, scene]);
  useEffect(() => {
    if (!scene) return;
    scene.s.bodyOverride = bodyColour;
    scene.s.colours.at = -1e9;
  }, [bodyColour, scene]);
  useEffect(() => {
    if (!scene) return;
    const { s } = scene;
    s.wears = look;
    return () => {
      s.wears = null;
    };
  }, [look, scene]);
  useFrame((dt, now) => {
    scene?.frame(scene.s, dt, now, live);
  });
  const connected = useStore((st) => !!st.device?.connected) || live;
  return (
    <div ref={host} className="controller-3d" onDoubleClick={() => scene?.recentre(scene.s)}>
      {shown === "failed" && <No3D />}
      {/* One row, top left: the link status (head) then the view tools, so
          the space around the controller stays free. */}
      <div className="controller-3d-tools">
        {head}
        <button
          className={still ? "on" : ""}
          aria-pressed={still}
          onClick={() => setStill((v) => !v)}
          title={tx("Stop the model moving with your controller")}
        >{tx("Hold still")}</button>
        {connected && !still && (
          <button onClick={() => scene?.recentre(scene.s)} title={tx("Face the controller straight ahead (or double-click it)")}>{tx("Re-centre")}</button>
        )}
      </div>
    </div>
  );
}
