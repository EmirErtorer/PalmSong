// The home screen: pick a song, feel it. Song mode first.
import { open } from "@tauri-apps/plugin-dialog";
import { AnimatePresence, motion } from "motion/react";
import { useRef } from "react";
import { AUDIO_EXTENSIONS, api } from "../lib/api";
import { feltMode, startListening } from "../lib/listen";
import { meters, openPicker, updateParams, updateSettings, useStore } from "../lib/store";
import { PRESETS, matchPreset, type FeelMode, type FeelParams, type Hand, type Preset } from "../lib/types";
import { Controller3D } from "../components/Controller3D";
import { Lyrics } from "../components/Lyrics";
import { Segmented, Slider, Toggle, useFrame } from "../components/Controls";
import { IconFolder, IconLibrary, IconListen, IconPlus } from "../components/Icons";
import { switchFlash } from "../components/Overlays";
import { ListenCard } from "../components/Listen";
import { BluetoothHint, linkDot, linkName, linkText } from "../components/LinkStatus";
import { Visualizer } from "../components/Visualizer";
import { SongControls } from "./SongControls";
import { thisComputer } from "../lib/os";

export async function pickFiles(folder = false) {
  const res = await open(
    folder
      ? { directory: true, multiple: true }
      : { multiple: true, filters: [{ name: "Audio", extensions: AUDIO_EXTENSIONS }] },
  );
  if (!res) return;
  const paths = Array.isArray(res) ? res : [res];
  if (paths.length) api.libraryAdd(paths, true);
}

const PRESET_INFO: Record<Preset, { name: string; desc: string; glyph: string }> = {
  punchy: { name: "Punchy", desc: "Kicks hit like fists", glyph: "M2 12h4l2-9 2 18 2-9h12" },
  deep: { name: "Deep", desc: "808s and sub drops", glyph: "M2 12c3 0 4-8 8-8s5 16 8 16 3-8 4-8" },
  rumble: { name: "Rumble", desc: "Full, continuous bass", glyph: "M2 12c1-3 2 3 3 0s2 3 3 0 2 3 3 0 2 3 3 0 2 3 3 0 2 3 3 0" },
  clean: { name: "Clean", desc: "Tight and subtle", glyph: "M2 12h6l2-4 2 4h12" },
};

const MODE_TITLE: Record<FeelMode, string> = { subwoofer: "Subwoofer", beat: "Beat", hybrid: "Hybrid", song: "Song" };

function Readouts() {
  const player = useStore((s) => s.player);
  const songMode = useStore((s) => feltMode(s) === "song");
  const device = useStore((s) => s.device);
  const ag = useRef<HTMLDivElement>(null);
  useFrame(() => {
    if (ag.current) {
      const v = meters.smooth.auto_gain_db;
      ag.current.textContent = `${v >= 0 ? "+" : ""}${v.toFixed(1)} dB`;
    }
  });
  const live = !!player?.listening;
  const a = live ? null : player?.analysis;
  return (
    <div className="stage-readouts">
      <div className="row" style={{ gap: 26 }}>
        {!live && <div className="readout">
          <div className="readout-value">{a ? Math.round(a.tempo) : player?.analyzing ? "…" : "–"}</div>
          <div className="readout-label">BPM</div>
        </div>}
        <div className="readout">
          <div className="readout-value" ref={ag}>
            0.0 dB
          </div>
          <div className="readout-label">Auto gain</div>
        </div>
        {a && !songMode && (
          <div className="readout">
            <div className="readout-value">{a.kicks}</div>
            <div className="readout-label">Kicks found</div>
          </div>
        )}
        {songMode && player?.song && (
          <div className="readout">
            <div className="readout-value">{Math.round(player.song.voiced * 100)}%</div>
            <div className="readout-label">With singing</div>
          </div>
        )}
      </div>
      <div className="readout" style={{ alignItems: "flex-end" }}>
        <div className="row" style={{ gap: 6 }}>
          <span className={linkDot(device)} />
          <span style={{ fontWeight: 600 }}>{linkText(device)}</span>
        </div>
        <div className="readout-label">
          {device?.connected ? `${linkName(device)} · ${device.battery ?? "–"}%` : "Connect it with a USB-C cable or Bluetooth"}
        </div>
      </div>
    </div>
  );
}

function SubwooferControls() {
  const params = useStore((s) => s.settings!.params);
  const sub = params.sub;
  const current = matchPreset(sub);
  const set = (patch: Partial<typeof sub>) => updateParams((p) => ({ ...p, sub: { ...p.sub, ...patch } }));
  return (
    <>
      <div className="card">
        <div className="card-head">
          <h3>Presets</h3>
          {!current && <span className="badge">Custom</span>}
        </div>
        <div className="presets">
          {(Object.keys(PRESETS) as Preset[]).map((p) => (
            <button key={p} className={`preset ${current === p ? "on" : ""}`} onClick={() => set({ ...PRESETS[p], mono: sub.mono })}>
              {current === p && <motion.div layoutId="preset-ring" className="preset-ring" transition={{ type: "spring", stiffness: 500, damping: 38 }} />}
              <svg className="preset-glyph" viewBox="0 0 26 24" fill="none" stroke="var(--accent)" strokeWidth="2" strokeLinecap="round">
                <path d={PRESET_INFO[p].glyph} />
              </svg>
              <div className="preset-name">{PRESET_INFO[p].name}</div>
              <div className="preset-desc">{PRESET_INFO[p].desc}</div>
            </button>
          ))}
        </div>
      </div>
      <div className="card">
        <div className="card-head">
          <h3>Tuning</h3>
          <span className="faint" style={{ fontSize: 11.5 }}>
            Applies instantly
          </span>
        </div>
        <div className="sliders">
          <Slider label="Intensity" value={sub.intensity} min={0} max={1} onChange={(v) => set({ intensity: v })} />
          <Slider label="Punch" value={sub.punch} min={0} max={1} onChange={(v) => set({ punch: v })} hint="How hard kicks and attacks hit over the bass body" />
          <Slider label="Depth" value={sub.depth} min={0} max={1} onChange={(v) => set({ depth: v })} hint="Weight of the deepest sub-bass, moved up into the range the actuators feel best" />
          <Slider
            label="Crossover"
            value={sub.crossover}
            min={60}
            max={150}
            step={1}
            format={(v) => `${Math.round(v)} Hz`}
            onChange={(v) => set({ crossover: v })}
            hint="Upper limit of what you feel"
          />
          <Slider label="Smoothness" value={sub.smoothness} min={0} max={1} onChange={(v) => set({ smoothness: v })} hint="Tight hits (low) or continuous rumble (high)" />
          <Slider
            label="Width"
            value={sub.mono ? 0 : sub.width}
            min={0}
            max={1.5}
            format={(v) => (sub.mono ? "Mono" : `${Math.round(v * 100)}%`)}
            onChange={(v) => set({ width: v, mono: false })}
            hint="Stereo image across the two grips"
          />
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">Mono</span>
            <Toggle label="Mono" on={sub.mono} onChange={(m) => set({ mono: m })} />
          </div>
        </div>
      </div>
    </>
  );
}

function BeatControls({ hybrid }: { hybrid: boolean }) {
  const params = useStore((s) => s.settings!.params);
  const b = params.beat;
  const set = (patch: Partial<typeof b>) => updateParams((p) => ({ ...p, beat: { ...p.beat, ...patch } }));
  return (
    <div className="card">
      <div className="card-head">
        <h3>{hybrid ? "Beat events + bass bed" : "Beat events"}</h3>
      </div>
      <div className="sliders">
        {hybrid && (
          <Slider label="Bass bed" value={params.hybrid_bed} min={0} max={1} onChange={(v) => updateParams((p) => ({ ...p, hybrid_bed: v }))} hint="Level of the Subwoofer signal under the events" />
        )}
        <Slider label="Events" value={b.intensity} min={0} max={1} onChange={(v) => set({ intensity: v })} />
        <Slider label="Kick thump" value={b.kick} min={0} max={1} onChange={(v) => set({ kick: v })} />
        <Slider label="Snare tap" value={b.snare} min={0} max={1} onChange={(v) => set({ snare: v })} />
        <Slider label="Hi-hat tick" value={b.hat} min={0} max={1} onChange={(v) => set({ hat: v })} />
      </div>
    </div>
  );
}

function QuickFx() {
  const s = useStore((st) => st.settings!);
  const live = useStore((st) => !!st.player?.listening);
  return (
    <div className="card">
      <div className="card-head">
        <h3>Triggers & light</h3>
      </div>
      <div className="col" style={{ gap: 12 }}>
        <div className="row" style={{ justifyContent: "space-between" }}>
          <span className="slider-label">Triggers</span>
          <Segmented
            id="trig-quick"
            value={s.triggers.mode}
            options={[
              { value: "off", label: "Off" },
              { value: "downbeats", label: "Pulse" },
              { value: "tension", label: "Build" },
              { value: "both", label: "Both" },
            ]}
            onChange={(mode) => updateSettings((x) => ({ ...x, triggers: { ...x.triggers, mode } }))}
          />
        </div>
        <div className="row" style={{ justifyContent: "space-between" }}>
          <span className="slider-label">Lightbar</span>
          <Segmented
            id="light-quick"
            value={s.lights.mode}
            options={[
              { value: "off", label: "Off" },
              { value: "energy", label: "Energy" },
              { value: "static", label: "Color" },
            ]}
            onChange={(mode) => updateSettings((x) => ({ ...x, lights: { ...x.lights, mode } }))}
          />
        </div>
        <div className="row" style={{ justifyContent: "space-between" }}>
          <span className="slider-label">Flash on beats</span>
          <Toggle label="Flash on beats" on={s.lights.flash_on_beats} onChange={switchFlash} />
        </div>
        {live && s.triggers.mode !== "off" && (
          <div className="faint" style={{ fontSize: 12 }}>
            The triggers only move with songs from your library.
          </div>
        )}
      </div>
    </div>
  );
}

/** On the stage while Song mode isn't ready for this song yet: says so,
 * shows the progress, and offers to start anyway. */
function SongNotice() {
  const player = useStore((s) => s.player);
  const songProgress = useStore((s) => s.songProgress);
  const t = player?.track;
  if (!t || player?.song) return null;
  const p = songProgress[t.path];
  const building = !!p || !!player?.song_building;
  const waiting = !!player?.waiting_for_song;
  if (!building && !waiting) return null;
  const pct = Math.round((p?.progress ?? 0) * 100);
  if (waiting) {
    return (
      <div className="song-notice">
        <div className="kicker" style={{ marginBottom: 2 }}>
          Song mode · {pct}%
        </div>
        <div className="song-notice-title">Getting this song ready to feel</div>
        <div className="progress" style={{ width: 260 }}>
          <div className="progress-fill" style={{ width: `${pct}%` }} />
        </div>
        <div className="muted" style={{ fontSize: 12.5, maxWidth: 360, textAlign: "center" }}>
          Separating the voice, instruments, bass and drums. It starts by itself when ready; this happens once per song.
        </div>
        <button className="btn" onClick={() => api.transport("play")}>
          Start now (feels like Hybrid until ready)
        </button>
      </div>
    );
  }
  return (
    <div className="song-strip">
      Song mode isn't ready for this song yet: you're feeling Hybrid · {pct}%
    </div>
  );
}

/** What each hand feels, under the grips. */
function HandLabels({ mode, params }: { mode: FeelMode; params: FeelParams }) {
  const hand: Hand = params.song?.melody_hand ?? "right";
  const same = params.sub.mono || params.sub.width === 0;
  const say = (side: "left" | "right") => {
    if (mode === "song") return hand === "both" ? "Everything" : `${hand === side ? "Voice and instruments" : "Bass"} · drums`;
    if (mode === "beat") return "Kicks, snares and hi-hats";
    const bass = same ? "Bass" : `Bass, ${side} side`;
    return mode === "hybrid" ? `${bass} · drums` : bass;
  };
  return (
    <>
      <div className="hand-label left">
        <b>Left hand</b>
        {say("left")}
      </div>
      <div className="hand-label right">
        <b>Right hand</b>
        {say("right")}
      </div>
    </>
  );
}

export function FeelView() {
  const settings = useStore((s) => s.settings);
  const player = useStore((s) => s.player);
  const library = useStore((s) => s.library);
  const libraryEmpty = library.length === 0;
  const canListen = useStore((s) => s.canListen);
  if (!settings) return null;
  const live = !!player?.listening;
  const mode = live && settings.params.mode === "song" ? "hybrid" : settings.params.mode;
  const hasTrack = !!player?.track;
  return (
    <div className="feel">
      <div className="col" style={{ gap: 0, minWidth: 0 }}>
        <div className="feel-head">
          <div>
            <AnimatePresence mode="wait">
              <motion.h1 key={mode} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -6 }} transition={{ duration: 0.18 }}>
                <span className="hot-text">{MODE_TITLE[mode]}</span>
              </motion.h1>
            </AnimatePresence>
            <div className="muted" style={{ marginTop: 4 }}>
              {mode === "song"
                ? settings.params.song?.melody_hand === "both"
                  ? "The voice's melody, the bass and the drums, in both hands."
                  : "The voice's melody in one hand, the bass in the other, drums in both."
                : mode === "subwoofer"
                ? "Your music's bass, in your hands."
                : mode === "beat"
                  ? "Designed hits for every kick, snare and hat."
                  : "A soft bass bed with beat hits on top."}
            </div>
          </div>
          <Segmented
            id="mode"
            big
            hot
            value={mode}
            options={[
              ...(live ? [] : [{ value: "song" as const, label: "Song" }]),
              { value: "subwoofer", label: "Subwoofer" },
              { value: "beat", label: "Beat" },
              { value: "hybrid", label: "Hybrid" },
            ]}
            onChange={(m) => updateParams((p) => ({ ...p, mode: m }))}
          />
        </div>
        <BluetoothHint />
        <div className="stage">
          <div className="stage-controller">
            <Readouts />
            <Controller3D />
            {mode === "song" && hasTrack && <SongNotice />}
            {(hasTrack || live) && <HandLabels mode={mode} params={settings.params} />}
            {!live && !hasTrack && libraryEmpty && (
              <motion.div className="empty-pick-bar first" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
                <div className="empty-title">Add a song, or drop one here</div>
                <button className="btn small primary" onClick={() => pickFiles(false)}>
                  <IconPlus /> Choose files
                </button>
                <button className="btn small" onClick={() => pickFiles(true)}>
                  <IconFolder /> Add folder
                </button>
                {canListen && (
                  <button className="btn small" onClick={() => startListening({ app: null })}>
                    <IconListen /> Any sound on {thisComputer}
                  </button>
                )}
              </motion.div>
            )}
            {!live && !hasTrack && !libraryEmpty && (
              <motion.div className="empty-pick-bar" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
                <span className="muted">Nothing playing</span>
                <button className="btn small primary" onClick={() => openPicker(true)}>
                  <IconLibrary /> Pick a song
                </button>
                {canListen && (
                  <button className="btn small" onClick={() => startListening({ app: null })}>
                    <IconListen /> Any sound on {thisComputer}
                  </button>
                )}
              </motion.div>
            )}
          </div>
          {hasTrack && !live && <Lyrics />}
          <Visualizer />
        </div>
      </div>
      <div className="side">
        {live && <ListenCard />}
        <div className="card">
          <Slider
            label="Master intensity"
            value={settings.params.master}
            min={0}
            max={1}
            onChange={(v) => updateParams((p) => ({ ...p, master: v }))}
          />
        </div>
        {mode === "song" && <SongControls />}
        {mode === "subwoofer" && <SubwooferControls />}
        {mode === "beat" && <BeatControls hybrid={false} />}
        {mode === "hybrid" && (
          <>
            <BeatControls hybrid />
            <SubwooferControls />
          </>
        )}
        <QuickFx />
      </div>
    </div>
  );
}
