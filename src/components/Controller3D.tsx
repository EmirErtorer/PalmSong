// The controller on the stage, in 3D. It turns with the real one, shows what each hand feels as
// dots spreading through that grip in the layer's colour, with rings on drum hits, and shakes a
// little. It has the real one's body colour, and its buttons, sticks and triggers move as you
// press them. "Hold still" freezes it face-on.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useFrame } from "../lib/frames";
import { useStore } from "../lib/store";
import type { Scene } from "./controller/scene";

const STILL_KEY = "palmsong.controllerStill";

type Stage = typeof import("./controller/scene");
// Three.js is most of the app's code, so it only loads for this.
const load = () => import("./controller/scene");

/** Gets the controller ready before a page shows it. */
export const prepareController = () => load().then((m) => void m.prepare());

export function Controller3D({ live = false, bodyColour = null, head = null }: { live?: boolean; bodyColour?: string | null; head?: ReactNode }) {
  const host = useRef<HTMLDivElement>(null);
  const [scene, setScene] = useState<{ s: Scene; frame: Stage["frame"]; recentre: Stage["recentre"] } | null>(null);
  useEffect(() => {
    let gone = false;
    let stop = () => {};
    load().then((m) => {
      if (gone) return;
      const shown = m.show(host.current!);
      stop = shown.stop;
      setScene({ ...m, s: shown.scene });
    });
    return () => {
      gone = true;
      stop();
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
  useFrame((dt, now) => {
    scene?.frame(scene.s, dt, now, live);
  });
  const connected = useStore((st) => !!st.device?.connected) || live;
  return (
    <div ref={host} className="controller-3d" onDoubleClick={() => scene?.recentre(scene.s)}>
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
          <button onClick={() => scene?.recentre(scene.s)} title="Face the controller straight ahead (or double-click it)">
            Re-centre
          </button>
        )}
      </div>
    </div>
  );
}
