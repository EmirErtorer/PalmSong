// WebGL note highway (PixiJS). Pure rendering: the engine judges hits and
// sends the song clock; this draws notes approaching a hit line at the
// display's refresh rate.
import { Application, Container, Graphics, Sprite, Text, Texture } from "pixi.js";
import { useEffect, useRef } from "react";

export interface HwNote {
  time: number;
  lane: number;
  hold: number;
}

export interface HighwayHandle {
  /** Song time sample from the engine (s). */
  setTime(t: number, playing: boolean): void;
  judge(index: number, lane: number, judgment: "perfect" | "good" | "miss"): void;
  press(lane: number, down: boolean): void;
}

export const LANE_LABELS = ["L2", "□", "✕", "○", "△", "R2"];
// L2, square, cross, circle, triangle, R2: the app's flat palette (no orange).
const LANE_COLORS = [0xa996ff, 0xff6688, 0x79c6f2, 0xff6b6b, 0x7be0a5, 0xd4f53c];
const LOOKAHEAD = 1.6;

export function Highway({ notes, speed, handleRef }: { notes: HwNote[]; speed: number; handleRef: React.MutableRefObject<HighwayHandle | null> }) {
  const host = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let destroyed = false;
    const app = new Application();
    const state = {
      songTime: -3,
      target: -3,
      playing: true,
      hit: new Set<number>(),
      missed: new Set<number>(),
      held: new Array(6).fill(false) as boolean[],
      flash: new Array(6).fill(0) as number[],
    };
    const popups: { text: Text; life: number }[] = [];

    (async () => {
      await app.init({ resizeTo: host.current!, backgroundAlpha: 0, antialias: true, autoDensity: true, resolution: window.devicePixelRatio || 1 });
      if (destroyed) {
        app.destroy(true);
        return;
      }
      host.current!.appendChild(app.canvas);
      const track = new Graphics();
      const tails = new Graphics();
      const receptors = new Graphics();
      const notesLayer = new Container();
      const fx = new Container();
      app.stage.addChild(track, tails, receptors, notesLayer, fx);

      // One gem texture per lane.
      const gem = (color: number, wide: boolean) => {
        const g = new Graphics();
        const w = wide ? 92 : 64;
        g.roundRect(0, 0, w, 26, 13).fill({ color, alpha: 1 });
        g.roundRect(4, 3, w - 8, 9, 5).fill({ color: 0xffffff, alpha: 0.35 });
        return app.renderer.generateTexture(g);
      };
      const textures: Texture[] = LANE_COLORS.map((c, i) => gem(c, i === 0 || i === 5));
      const pool: Sprite[] = [];
      const labels = LANE_LABELS.map((l, i) => {
        const t = new Text({ text: l, style: { fill: LANE_COLORS[i], fontSize: 15, fontWeight: "700", fontFamily: "-apple-system, system-ui" } });
        t.anchor.set(0.5);
        app.stage.addChild(t);
        return t;
      });

      const geom = () => {
        const W = app.screen.width;
        const H = app.screen.height;
        const hitY = H - 90;
        const horizon = H * 0.08;
        const cx = W / 2;
        const laneW = Math.min(110, (W - 80) / 6);
        return { W, H, hitY, horizon, cx, laneW };
      };
      // Perspective: z = 0 at the hit line, 1 at the far end.
      const project = (lane: number, z: number) => {
        const { hitY, horizon, cx, laneW } = geom();
        const s = 1 / (1 + z * 2.4);
        const x0 = cx + (lane - 2.5) * laneW;
        return { x: cx + (x0 - cx) * s, y: horizon + (hitY - horizon) * s, s };
      };

      app.ticker.add((tk) => {
        const dt = tk.deltaMS / 1000;
        if (state.playing) state.songTime += dt;
        // Follow the engine clock smoothly.
        const err = state.target - state.songTime;
        if (Math.abs(err) > 0.12) state.songTime = state.target;
        else state.songTime += err * Math.min(1, dt * 8);
        const now = state.songTime;
        const { H, hitY, laneW } = geom();
        const look = LOOKAHEAD / speed;

        track.clear();
        for (let l = 0; l <= 6; l++) {
          const a = project(l - 0.5, 0);
          const b = project(l - 0.5, 1);
          track.moveTo(a.x, a.y).lineTo(b.x, b.y).stroke({ color: 0xffffff, alpha: l === 0 || l === 6 ? 0.18 : 0.07, width: 1 });
        }
        // Beat-ish scrolling bars for motion.
        for (let k = 0; k < 8; k++) {
          const phase = ((now / 0.5) % 1 + 1) % 1;
          const z = ((k + 1 - phase) * 0.5) / look;
          if (z > 1) continue;
          const a = project(-0.5, z);
          const b = project(5.5, z);
          track.moveTo(a.x, a.y).lineTo(b.x, b.y).stroke({ color: 0xffffff, alpha: 0.04 * (1 - z), width: 1 });
        }
        const l0 = project(-0.5, 0);
        const l1 = project(5.5, 0);
        track.moveTo(l0.x, hitY).lineTo(l1.x, hitY).stroke({ color: 0xffffff, alpha: 0.5, width: 2 });

        receptors.clear();
        for (let l = 0; l < 6; l++) {
          state.flash[l] = Math.max(0, state.flash[l] - dt * 3.5);
          const p = project(l, 0);
          const w = (l === 0 || l === 5 ? 92 : 64) * 1.0;
          const glow = Math.max(state.held[l] ? 0.55 : 0, state.flash[l]);
          receptors.roundRect(p.x - w / 2, hitY - 13, w, 26, 13).stroke({ color: LANE_COLORS[l], alpha: 0.5 + glow * 0.5, width: 2 });
          if (glow > 0) receptors.roundRect(p.x - w / 2, hitY - 13, w, 26, 13).fill({ color: LANE_COLORS[l], alpha: glow * 0.45 });
          labels[l].position.set(p.x, H - 40);
          labels[l].alpha = 0.6 + glow * 0.4;
        }

        tails.clear();
        let used = 0;
        for (let i = 0; i < notes.length; i++) {
          const n = notes[i];
          const z = (n.time - now) / look;
          const zEnd = (n.time + n.hold - now) / look;
          if (zEnd < -0.15) continue;
          if (z > 1) break;
          if (state.hit.has(i) && n.hold === 0) continue;
          if (n.hold > 0) {
            const a = project(n.lane, Math.max(0, z));
            const b = project(n.lane, Math.min(1, zEnd));
            const w0 = 22 * a.s;
            const w1 = 22 * b.s;
            const holding = state.hit.has(i) && state.held[n.lane];
            tails
              .poly([a.x - w0 / 2, a.y, a.x + w0 / 2, a.y, b.x + w1 / 2, b.y, b.x - w1 / 2, b.y])
              .fill({ color: LANE_COLORS[n.lane], alpha: holding ? 0.85 : state.missed.has(i) ? 0.15 : 0.45 });
          }
          if (state.hit.has(i)) continue;
          if (z < -0.12) continue;
          const p = project(n.lane, Math.max(z, -0.12));
          let sp = pool[used];
          if (!sp) {
            sp = new Sprite();
            sp.anchor.set(0.5);
            notesLayer.addChild(sp);
            pool.push(sp);
          }
          sp.texture = textures[n.lane];
          sp.visible = true;
          sp.position.set(p.x, p.y);
          sp.scale.set(p.s);
          sp.alpha = state.missed.has(i) ? 0.25 : Math.min(1, (1 - z) * 3);
          used++;
        }
        for (let k = used; k < pool.length; k++) pool[k].visible = false;

        for (let k = popups.length - 1; k >= 0; k--) {
          const p = popups[k];
          p.life -= dt;
          p.text.y -= dt * 40;
          p.text.alpha = Math.max(0, p.life / 0.6);
          if (p.life <= 0) {
            fx.removeChild(p.text);
            p.text.destroy();
            popups.splice(k, 1);
          }
        }
        void laneW;
      });

      handleRef.current = {
        setTime(t, playing) {
          state.target = t;
          state.playing = playing;
        },
        judge(index, lane, j) {
          if (j === "miss") state.missed.add(index);
          else {
            state.hit.add(index);
            state.flash[lane] = 1;
          }
          const p = project(lane, 0);
          const t = new Text({
            text: j.toUpperCase(),
            style: {
              fill: j === "perfect" ? 0xffffff : j === "good" ? 0x93c5fd : 0xf87171,
              fontSize: j === "perfect" ? 18 : 15,
              fontWeight: "800",
              fontFamily: "-apple-system, system-ui",
              letterSpacing: 1,
            },
          });
          t.anchor.set(0.5);
          t.position.set(p.x, geom().hitY - 34);
          fx.addChild(t);
          popups.push({ text: t, life: 0.6 });
        },
        press(lane, down) {
          state.held[lane] = down;
          if (down) state.flash[lane] = Math.max(state.flash[lane], 0.35);
        },
      };
    })();

    return () => {
      destroyed = true;
      handleRef.current = null;
      try {
        app.destroy(true, { children: true });
      } catch {
        /* not initialised yet */
      }
    };
  }, [notes, speed, handleRef]);

  return <div ref={host} style={{ position: "absolute", inset: 0 }} />;
}
