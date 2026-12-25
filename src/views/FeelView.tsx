// The home screen: pick a song, feel it. Song mode first.
import { open } from "@tauri-apps/plugin-dialog";
import { AnimatePresence, motion } from "motion/react";
import { AUDIO_EXTENSIONS, api } from "../lib/api";
import { startListening } from "../lib/listen";
import { openPicker, updateParams, updateSettings, useStore } from "../lib/store";
import { BASS_BED_DEFAULT, BEAT_DEFAULTS, MASTER_DEFAULT, PRESETS, SONG_DEFAULTS, matchPreset, type FeelFor, type FeelMode, type FeelParams, type Hand, type Preset } from "../lib/types";
import { Lyrics } from "../components/lyrics/Lyrics";
import { Segmented, Slider, Toggle } from "../components/Controls";
import { FoldCard, pick } from "../components/FoldCard";
import { IconFolder, IconLibrary, IconListen, IconPlus } from "../components/Icons";
import { switchFlash } from "../components/Overlays";
import { ListenCard } from "../components/Listen";
import { LinkHint, linkDot, linkName, linkText } from "../components/LinkStatus";
import { ModePicker, TriggerPicker } from "../components/Picks";
import { Visualizer } from "../components/Visualizer";
import { SongControls, WaitUntilReady } from "./SongControls";
import { SongFacts } from "../components/SongFacts";
import { thisComputer } from "../lib/os";
import { Stage } from "../components/Stage";

/** Adds music files or a folder to the library. Nothing starts playing. */
export async function pickFiles(folder = false) {
  const res = await open(
    folder
      ? { directory: true, multiple: true }
      : { multiple: true, filters: [{ name: "Audio", extensions: AUDIO_EXTENSIONS }] },
  );
  if (!res) return;
  const paths = Array.isArray(res) ? res : [res];
  if (paths.length) api.libraryAdd(paths);
}

const PRESET_INFO: Record<Preset, { name: string; desc: string; glyph: string }> = {
  punchy: { name: "Punchy", desc: "Hard-hitting kicks", glyph: "M2 12h4l2-9 2 18 2-9h12" },
  deep: { name: "Deep", desc: "808s and sub drops", glyph: "M2 12c3 0 4-8 8-8s5 16 8 16 3-8 4-8" },
  rumble: { name: "Rumble", desc: "Full, continuous bass", glyph: "M2 12c1-3 2 3 3 0s2 3 3 0 2 3 3 0 2 3 3 0 2 3 3 0 2 3 3 0" },
  clean: { name: "Clean", desc: "Tight and subtle", glyph: "M2 12h6l2-4 2 4h12" },
};

const MODE_TITLE: Record<FeelMode, string> = { subwoofer: "Subwoofer", beat: "Beat", hybrid: "Hybrid", song: "Song" };

/** The controller's link, top right of the stage. The song's numbers are in
 * the side column (SongFacts), where they explain themselves. */
function Readouts() {
  const device = useStore((s) => s.device);
  return (
    <div className="stage-link" title={device?.connected ? undefined : "Connect it with a USB-C cable or Bluetooth"}>
      <span className={linkDot(device)} />
      <span className="stage-link-name">{linkText(device)}</span>
      {device?.connected && (
        <span className="stage-link-sub">
          {linkName(device)} · {device.battery ?? "–"}%
        </span>
      )}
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
      <FoldCard id="presets" title="Presets" summary={current ? PRESET_INFO[current].name : "Custom"} badge={!current && <span className="badge">Custom</span>}>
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
      </FoldCard>
      <FoldCard id="tuning" title="Tuning" resets={{ now: { ...sub }, usual: { ...PRESETS.punchy }, set }}>
        <div className="sliders">
          <Slider label="Intensity" value={sub.intensity} min={0} max={1} onChange={(v) => set({ intensity: v })} />
          <Slider label="Punch" value={sub.punch} min={0} max={1} onChange={(v) => set({ punch: v })} hint="How hard drum hits feel over the bass" />
          <Slider label="Depth" value={sub.depth} min={0} max={1} onChange={(v) => set({ depth: v })} hint="Strength of the deepest bass" />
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
            hint="Left and right separation"
          />
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">Mono</span>
            <Toggle label="Mono" on={sub.mono} onChange={(m) => set({ mono: m })} />
          </div>
        </div>
      </FoldCard>
    </>
  );
}

function BeatControls({ hybrid }: { hybrid: boolean }) {
  const params = useStore((s) => s.settings!.params);
  const b = params.beat;
  const set = (patch: Partial<typeof b>) => updateParams((p) => ({ ...p, beat: { ...p.beat, ...patch } }));
  return (
    <FoldCard
      id="drums"
      title={hybrid ? "Drums + bass" : "Drums"}
      resets={{
        now: { ...b, bed: hybrid ? params.hybrid_bed : BASS_BED_DEFAULT },
        usual: { ...BEAT_DEFAULTS, bed: BASS_BED_DEFAULT },
        set: ({ bed, ...beat }) => updateParams((p) => ({ ...p, beat, hybrid_bed: hybrid ? bed : p.hybrid_bed })),
      }}
    >
      <div className="sliders">
        {hybrid && (
          <Slider label="Bass bed" value={params.hybrid_bed} min={0} max={1} onChange={(v) => updateParams((p) => ({ ...p, hybrid_bed: v }))} hint="How strong the bass is under the drums" />
        )}
        <Slider label="Events" value={b.intensity} min={0} max={1} onChange={(v) => set({ intensity: v })} />
        <Slider label="Kick thump" value={b.kick} min={0} max={1} onChange={(v) => set({ kick: v })} />
        <Slider label="Snare tap" value={b.snare} min={0} max={1} onChange={(v) => set({ snare: v })} />
        <Slider label="Hi-hat tick" value={b.hat} min={0} max={1} onChange={(v) => set({ hat: v })} />
      </div>
    </FoldCard>
  );
}

function QuickFx() {
  const s = useStore((st) => st.settings!);
  const live = useStore((st) => !!st.player?.listening);
  return (
    <FoldCard
      id="quickFx"
      title="Triggers & light"
      resets={{
        now: { triggers: s.triggers.mode, light: s.lights.mode, flash: s.lights.flash_on_beats },
        usual: { triggers: "off", light: "energy", flash: false },
        set: (v) =>
          updateSettings((x) => ({
            ...x,
            triggers: { ...x.triggers, mode: v.triggers as typeof x.triggers.mode },
            lights: { ...x.lights, mode: v.light as typeof x.lights.mode, flash_on_beats: v.flash },
          })),
      }}
    >
      <div className="col" style={{ gap: 12 }}>
        <div className="row" style={{ justifyContent: "space-between" }}>
          <span className="slider-label">Triggers</span>
          <TriggerPicker id="trig-quick" value={s.triggers.mode} />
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
    </FoldCard>
  );
}

/** On the stage while Song mode isn't ready for this song yet: says so,
 * shows the progress, and offers to start anyway. */
function SongNotice() {
  const player = useStore((s) => s.player);
  const songProgress = useStore((s) => s.songProgress);
  const model = useStore((s) => s.model);
  const songMode = useStore((s) => s.settings?.params.mode === "song");
  const t = player?.track;
  if (!t || (player?.song && !player.waiting_for_song)) return null;
  if (songMode && model && !model.installed && !player?.listening) {
    return (
      <div className="song-strip row">
        <span>
          {model.downloading
            ? `Downloading Song mode · ${Math.round(model.progress * 100)}%. Using Hybrid for now.`
            : `Song mode needs a ${Math.round(model.sizeMb)} MB download. Using Hybrid for now.`}
        </span>
        {!model.downloading && (
          <button className="btn small" onClick={() => api.modelDownload()}>
            Download
          </button>
        )}
      </div>
    );
  }
  const p = songProgress[t.path];
  const building = !!p || !!player?.song_building;
  const waiting = !!player?.waiting_for_song;
  if (!building && !waiting) return null;
  const pct = Math.round((p?.progress ?? 0) * 100);
  if (waiting) {
    const words = !!player?.song;
    return (
      <div className="song-notice">
        <div className="kicker" style={{ marginBottom: 2 }}>
          {words ? "Lyrics" : "Song mode"} · {pct}%
        </div>
        <div className="song-notice-title">{words ? "Almost ready: getting its lyrics" : "Getting this song ready to feel"}</div>
        <div className="progress" style={{ width: 260 }}>
          <div className="progress-fill" style={{ width: `${pct}%` }} />
        </div>
        <div className="muted" style={{ fontSize: 12.5, maxWidth: 360, textAlign: "center" }}>
          {words
            ? "It plays once the lyrics are timed. Only needed once."
            : "Splitting the song into parts. It plays when ready."}
        </div>
        <button className="btn" onClick={() => api.transport("play")}>
          {words ? "Play now, add lyrics later" : "Play now in Hybrid"}
        </button>
      </div>
    );
  }
  return (
    <div className="song-strip">
      Playing in Hybrid while Song mode gets ready · {pct}%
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

/** Whose mode and intensity this is: every song's, its genre's or its own. */
function FeelForWhom({ genre, feelOf }: { genre?: string | null; feelOf?: string | null }) {
  const now = (feelOf?.split(":")[0] as FeelFor | undefined) ?? "all";
  return (
    <div className="feel-for">
      <span className="slider-label" title="This song will always use this mode and strength.">
        Keep this feel for
      </span>
      <Segmented
        id="feel-for"
        value={now}
        options={[{ value: "all", label: "All songs" }, ...(genre?.trim() ? [{ value: "genre" as const, label: genre.trim() }] : []), { value: "song", label: "This song" }]}
        onChange={(what) => api.feelFor(what)}
      />
    </div>
  );
}

/** What each mode does, under its name. */
const WHAT_FOR: Record<FeelMode | "songBoth", string> = {
  song: "Voice in one hand, bass in the other, drums in both.",
  songBoth: "Voice, bass and drums in both hands.",
  subwoofer: "The bass from your music.",
  beat: "A hit for every kick, snare and hi-hat.",
  hybrid: "Drums over soft bass.",
};

export function FeelView() {
  const settings = useStore((s) => s.settings);
  const live = useStore((s) => !!s.player?.listening);
  const hasTrack = useStore((s) => !!s.player?.track);
  const genre = useStore((s) => s.player?.track?.genre);
  const library = useStore((s) => s.library);
  const libraryEmpty = library.length === 0;
  const canListen = useStore((s) => s.canListen);
  if (!settings) return null;
  const mode = live && settings.params.mode === "song" ? "hybrid" : settings.params.mode;
  const song = { ...SONG_DEFAULTS, ...settings.params.song };
  // Reset with the strength where they're shown beside it.
  const waits = mode === "song" && !live ? (["wait_until_ready", "wait_for_lyrics"] as const) : [];
  const anySound = canListen && (
    <button className="btn small" onClick={() => startListening({ app: null })}>
      <IconListen /> Any sound on {thisComputer}
    </button>
  );
  return (
    <div className="feel">
      <div className="col" style={{ gap: 0, minWidth: 0 }}>
        <div className="feel-head">
          <AnimatePresence mode="wait">
            <motion.h1 key={mode} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -6 }} transition={{ duration: 0.18 }}>
              <span className="hot-text">{MODE_TITLE[mode]}</span>
            </motion.h1>
          </AnimatePresence>
          <div className="feel-what muted">{WHAT_FOR[mode === "song" && settings.params.song?.melody_hand === "both" ? "songBoth" : mode]}</div>
          <ModePicker id="mode" big value={mode} live={live} />
        </div>
        <LinkHint />
        <div className="stage">
          <Stage songMode={mode === "song"} head={<Readouts />}>
            {(music) => (
              <>
                {mode === "song" && hasTrack && <SongNotice />}
                {!music && (hasTrack || live) && <HandLabels mode={mode} params={settings.params} />}
                {!live && !hasTrack && libraryEmpty && (
                  <motion.div className="empty-pick-bar first" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
                    <div className="empty-title">Add a song, or drop one here</div>
                    <button className="btn small primary" onClick={() => pickFiles(false)}>
                      <IconPlus /> Choose files
                    </button>
                    <button className="btn small" onClick={() => pickFiles(true)}>
                      <IconFolder /> Add folder
                    </button>
                    {anySound}
                  </motion.div>
                )}
                {!live && !hasTrack && !libraryEmpty && (
                  <motion.div className="empty-pick-bar" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
                    <span className="muted">Nothing playing</span>
                    <button className="btn small primary" onClick={() => openPicker(true)}>
                      <IconLibrary /> Pick a song
                    </button>
                    {anySound}
                  </motion.div>
                )}
              </>
            )}
          </Stage>
          {hasTrack && !live && <Lyrics />}
          <Visualizer />
        </div>
      </div>
      <div className="side">
        {live && <ListenCard />}
        <FoldCard
          id="strength"
          title="Strength"
          summary={`${Math.round(settings.params.master * 100)}%`}
          resets={{
            now: { master: settings.params.master, ...pick(song, ...waits) },
            usual: { master: MASTER_DEFAULT, ...pick(SONG_DEFAULTS, ...waits) },
            set: ({ master, ...wait }) => updateParams((p) => ({ ...p, master, song: { ...SONG_DEFAULTS, ...p.song, ...wait } })),
          }}
        >
          <Slider
            label="Master intensity"
            value={settings.params.master}
            min={0}
            max={1}
            onChange={(v) => updateParams((p) => ({ ...p, master: v }))}
          />
          {hasTrack && !live && <FeelForWhom genre={genre} feelOf={settings.feelOf} />}
          {mode === "song" && !live && <WaitUntilReady />}
        </FoldCard>
        <SongFacts />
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
