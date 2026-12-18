// Development page for the 3D controller (lab/controller.html under
// `pnpm dev`): turn it by hand and fake the haptics, without the engine.
import { useState } from "react";
import ReactDOM from "react-dom/client";
import * as THREE from "three";
import { Controller3D } from "../components/Controller3D";
import { BODY_COLOURS } from "../components/controller/bodyColours";
import { meters } from "../lib/store";
import "../styles/index.css";

// Start values can come from the URL, e.g. ?pitch=0&yaw=90&left=0&colour=02.
const query = new URLSearchParams(location.search);
// buttons is MeterFrame.buttons (e.g. 2 = cross, 0x20000 = D-pad right).
const start = { pitch: 34, yaw: 0, roll: 0, left: 0.3, right: 0.6, drums: 0, lx: 0, ly: 0, rx: 0, ry: 0, l2: 0, r2: 0, tx: -1, ty: -1, buttons: 0x80000 };
for (const k of Object.keys(start) as (keyof typeof start)[]) if (query.has(k)) start[k] = Number(query.get(k));

function orient(v: typeof start) {
  const q = new THREE.Quaternion().setFromEuler(
    new THREE.Euler((v.pitch * Math.PI) / 180, (v.yaw * Math.PI) / 180, (v.roll * Math.PI) / 180, "YXZ"),
  );
  meters.raw.orient = [q.w, q.x, q.y, q.z];
  meters.smooth.out_l = v.left;
  meters.smooth.out_r = v.right;
  meters.raw.kick = v.drums;
  meters.raw.buttons = v.buttons;
  meters.raw.sticks = [v.lx, v.ly, v.rx, v.ry];
  meters.raw.triggers = [v.l2, v.r2];
  meters.raw.touch = [v.tx, v.ty, -1, -1];
}

const UNIT = new Set(["left", "right", "drums", "l2", "r2"]);
// Touch is 0..1 with -1 meaning no finger.
const SIGNED = new Set(["lx", "ly", "rx", "ry"]);

function Lab() {
  const [v, setV] = useState(start);
  const [colour, setColour] = useState(query.get("colour") ?? "00");
  const set = (k: keyof typeof v, x: number) => {
    const n = { ...v, [k]: x };
    setV(n);
    orient(n);
  };
  return (
    <div style={{ position: "fixed", inset: 0, display: "flex", flexDirection: "column", background: "var(--bg)" }}>
      <div className="stage-controller" style={{ flex: 1, height: "auto" }}>
        <Controller3D live bodyColour={colour} />
      </div>
      <div style={{ display: "flex", gap: 16, padding: 12, flexWrap: "wrap", color: "var(--text)" }}>
        {(Object.keys(v) as (keyof typeof v)[]).filter((k) => k !== "buttons").map((k) => (
          <label key={k} style={{ display: "flex", flexDirection: "column", fontSize: 11 }}>
            {k} {v[k]}
            <input
              id={`lab-${k}`}
              type="range"
              min={UNIT.has(k) ? 0 : SIGNED.has(k) || k === "tx" || k === "ty" ? -1 : -180}
              max={UNIT.has(k) || SIGNED.has(k) || k === "tx" || k === "ty" ? 1 : 180}
              step={UNIT.has(k) || SIGNED.has(k) || k === "tx" || k === "ty" ? 0.01 : 1}
              value={v[k]}
              onChange={(e) => set(k, Number(e.target.value))}
            />
          </label>
        ))}
        <label style={{ display: "flex", flexDirection: "column", fontSize: 11 }}>
          colour
          <select id="lab-colour" value={colour} onChange={(e) => setColour(e.target.value)}>
            {Object.entries(BODY_COLOURS).map(([code, b]) => (
              <option key={code} value={code}>
                {code} {b.name}
              </option>
            ))}
          </select>
        </label>
      </div>
    </div>
  );
}

orient(start);
ReactDOM.createRoot(document.getElementById("root")!).render(<Lab />);
