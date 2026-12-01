// Development page for the 3D controller (lab/controller.html under
// `pnpm dev`): turn it by hand and fake the haptics, without the engine.
import { useState } from "react";
import ReactDOM from "react-dom/client";
import * as THREE from "three";
import { Controller3D } from "../components/Controller3D";
import { BODY_COLOURS } from "../components/controller/bodyColours";
import { meters } from "../lib/store";
import "../styles.css";

// Start values can come from the URL, e.g. ?pitch=0&yaw=90&left=0&colour=02.
const query = new URLSearchParams(location.search);
const start = { pitch: 34, yaw: 0, roll: 0, left: 0.3, right: 0.6, drums: 0 };
for (const k of Object.keys(start) as (keyof typeof start)[]) if (query.has(k)) start[k] = Number(query.get(k));

function orient(v: typeof start) {
  const q = new THREE.Quaternion().setFromEuler(
    new THREE.Euler((v.pitch * Math.PI) / 180, (v.yaw * Math.PI) / 180, (v.roll * Math.PI) / 180, "YXZ"),
  );
  meters.raw.orient = [q.w, q.x, q.y, q.z];
  meters.smooth.out_l = v.left;
  meters.smooth.out_r = v.right;
  meters.raw.kick = v.drums;
}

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
        {(Object.keys(v) as (keyof typeof v)[]).map((k) => (
          <label key={k} style={{ display: "flex", flexDirection: "column", fontSize: 11 }}>
            {k} {v[k]}
            <input
              id={`lab-${k}`}
              type="range"
              min={k === "left" || k === "right" || k === "drums" ? 0 : -180}
              max={k === "left" || k === "right" || k === "drums" ? 1 : 180}
              step={k === "left" || k === "right" || k === "drums" ? 0.01 : 1}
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
