// Song mode's side panel: what state the current song is in (model download,
// preparing, ready, problem) and the controls for each layer.
import type { ReactNode } from "react";
import { api } from "../lib/api";
import { openPicker, setState, updateParams, updateSettings, useStore } from "../lib/store";
import type { SeparationModel, SongFocus, SongParams } from "../lib/types";
import { Segmented, Slider, Toggle } from "../components/Controls";
import { yourComputer } from "../lib/os";

/** Song mode settings as the engine fills them in when missing. */
export const SONG_DEFAULTS: SongParams = {
  voice: 1,
  instrument: 0.7,
  instrument_texture: 0,
  bass: 0.8,
  drums: 0.6,
  rich: false,
  melody_hand: "right",
  focus: "all",
  steps: 0.6,
  low_hz: 70,
  high_hz: 280,
  wait_until_ready: true,
};

const NOTE = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
function noteName(m: number) {
  const r = Math.round(m);
  return `${NOTE[((r % 12) + 12) % 12]}${Math.floor(r / 12) - 1}`;
}

export function ProgressBar({ value }: { value: number }) {
  return (
    <div className="progress">
      <div className="progress-fill" style={{ width: `${Math.round(Math.min(1, Math.max(0, value)) * 100)}%` }} />
    </div>
  );
}

export const STAGE: Record<string, string> = {
  start: "Getting ready",
  decode: "Reading the file",
  separate: "Separating voice, instruments, bass and drums",
  melody: "Following the voice",
  instrument: "Following the instruments",
  lyrics: "Writing the lyrics",
  translate: "Translating the lyrics",
};

/** Asks for the download that splits songs into their parts. */
export function ModelSetup({ children }: { children: ReactNode }) {
  const model = useStore((s) => s.model);
  const size = Math.round(model?.sizeMb ?? 166);
  return (
    <div className="card song-status">
      <div className="card-head">
        <h3>One-time setup</h3>
      </div>
      <div className="muted" style={{ fontSize: 13 }}>
        {children} a {size} MB model to split each song into voice, instruments, bass and drums. It runs on {yourComputer}; nothing is uploaded.
      </div>
      {model?.downloading ? (
        <div className="col" style={{ gap: 6, marginTop: 12 }}>
          <ProgressBar value={model.progress} />
          <span className="faint tabular" style={{ fontSize: 12 }}>
            Downloading {Math.round(model.progress * 100)}%
          </span>
        </div>
      ) : (
        <>
          {model?.error && (
            <div className="err-text" style={{ marginTop: 10 }}>
              {model.error}
            </div>
          )}
          <button className="btn primary" style={{ marginTop: 12 }} onClick={() => api.modelDownload()}>
            {model?.error ? "Try again" : `Download (${size} MB)`}
          </button>
        </>
      )}
    </div>
  );
}

export function SongStatus() {
  const model = useStore((s) => s.model);
  const player = useStore((s) => s.player);
  const songProgress = useStore((s) => s.songProgress);
  const songError = useStore((s) => s.songError);
  const track = player?.track;
  // Progress events start once separation runs; before that (loading the
  // model, reading the file) the status flag already says it's under way.
  const building = track
    ? (songProgress[track.path] ?? (player?.song_building ? { stage: "start", progress: 0 } : undefined))
    : undefined;
  const error = track ? songError[track.path] : undefined;
  const song = player?.song;

  if (!model?.installed) return <ModelSetup>Song mode uses</ModelSetup>;
  if (!track) {
    return (
      <div className="card song-status">
        <div className="card-head">
          <h3>Song mode</h3>
        </div>
        <div className="muted" style={{ fontSize: 13 }}>
          Pick a song. The voice's melody goes to one hand, the bass to the other, drums to both.
        </div>
        <button className="btn primary" style={{ marginTop: 12 }} onClick={() => openPicker(true)}>
          Choose a song
        </button>
      </div>
    );
  }
  if (building) {
    return (
      <div className="card song-status">
        <div className="card-head">
          <h3>Preparing this song</h3>
          <span className="faint tabular">{Math.round(building.progress * 100)}%</span>
        </div>
        <ProgressBar value={building.progress} />
        <div className="faint" style={{ fontSize: 12, marginTop: 8 }}>
          {STAGE[building.stage] ?? building.stage}. Takes about a third of the song's length, once per song.{" "}
          {player?.waiting_for_song ? "The song starts by itself when it's ready." : "Until it's ready it feels like Hybrid."}
        </div>
      </div>
    );
  }
  if (error) {
    return (
      <div className="card song-status">
        <div className="card-head">
          <h3>Couldn't prepare this song</h3>
        </div>
        <div className="err-text">{error}</div>
        <button className="btn" style={{ marginTop: 12 }} onClick={() => api.songRetry()}>
          Try again
        </button>
      </div>
    );
  }
  if (song) {
    return (
      <div className="card song-status">
        <div className="card-head">
          <h3>Ready</h3>
          <span className="badge">{song.cached ? "Prepared earlier" : `Prepared in ${Math.round(song.build_secs)} s`}</span>
        </div>
        <div className="song-facts">
          <div>
            <b>{Math.round(song.voiced * 100)}%</b>
            <span>with singing</span>
          </div>
          <div>
            <b>{song.notes > 0 ? `${noteName(song.low)}–${noteName(song.high)}` : "–"}</b>
            <span>voice range</span>
          </div>
          <div>
            <b>{song.drum_hits.toLocaleString()}</b>
            <span>drum hits</span>
          </div>
        </div>
      </div>
    );
  }
  return (
    <div className="card song-status">
      <div className="card-head">
        <h3>Waiting to prepare</h3>
      </div>
      <div className="faint" style={{ fontSize: 12 }}>
        This song hasn't been prepared for Song mode yet.
      </div>
      <button className="btn" style={{ marginTop: 12 }} onClick={() => api.songRetry()}>
        Prepare now
      </button>
    </div>
  );
}

/** Which model splits songs into their parts (development builds only).
 * Each keeps its own prepared songs. */
function Separation() {
  const model = useStore((s) => s.settings?.separation ?? "spleeter");
  const choose = (separation: SeparationModel) => {
    updateSettings((s) => ({ ...s, separation }));
    // The engine has it once the settings are saved.
    setTimeout(() => api.modelStatus().then((m) => setState({ model: m })), 300);
  };
  return (
    <div className="card">
      <div className="card-head">
        <h3>Splitting songs</h3>
      </div>
      <div className="col" style={{ gap: 8 }}>
        <div className="seg-full">
          <Segmented<SeparationModel>
            id="song-model"
            value={model}
            options={[
              { value: "spleeter", label: "Spleeter" },
              { value: "htdemucs", label: "HT-Demucs" },
            ]}
            onChange={choose}
          />
        </div>
        <div className="faint" style={{ fontSize: 12 }}>
          {model === "spleeter"
            ? "Fast and free to share. Separates a little less cleanly. 157 MB."
            : "Cleaner, but slower, and only for testing: its licence doesn't allow sharing PalmSong with it. 166 MB."}{" "}
          Songs prepared with one stay prepared when you switch back.
        </div>
      </div>
    </div>
  );
}

export function SongControls() {
  const params = useStore((s) => s.settings!.params);
  const sp: SongParams = { ...SONG_DEFAULTS, ...params.song };
  const set = (patch: Partial<SongParams>) => updateParams((p) => ({ ...p, song: { ...SONG_DEFAULTS, ...p.song, ...patch } }));
  return (
    <>
      <SongStatus />
      <div className="card">
        <div className="card-head">
          <h3>What you feel</h3>
        </div>
        <div className="col" style={{ gap: 12 }}>
          <span className="slider-label">Focus</span>
          <div className="seg-full" style={{ marginTop: -6 }}>
            <Segmented<SongFocus>
              id="song-focus"
              value={sp.focus}
              options={[
                { value: "all", label: "All" },
                { value: "voice", label: "Voice" },
                { value: "instrument", label: "Instr." },
                { value: "bass", label: "Bass" },
                { value: "drums", label: "Drums" },
              ]}
              onChange={(focus) => set({ focus })}
            />
          </div>
          <div className="faint" style={{ fontSize: 12, marginTop: -4 }}>
            {sp.focus === "all"
              ? "Everything together. Pick one layer to feel it alone, in both hands."
              : `Only the ${sp.focus === "instrument" ? "instruments" : sp.focus}, in both hands.`}
          </div>
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">Style</span>
            <Segmented
              id="song-style"
              value={sp.rich ? "rich" : "simple"}
              options={[
                { value: "simple", label: "Simple" },
                { value: "rich", label: "Rich" },
              ]}
              onChange={(v) => set({ rich: v === "rich" })}
            />
          </div>
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">Melody hand</span>
            <Segmented
              id="song-hand"
              value={sp.melody_hand}
              options={[
                { value: "left", label: "Left" },
                { value: "right", label: "Right" },
                { value: "both", label: "Both" },
              ]}
              onChange={(melody_hand) => set({ melody_hand })}
            />
          </div>
        </div>
      </div>
      <div className="card">
        <div className="card-head">
          <h3>Layers</h3>
          <span className="faint" style={{ fontSize: 11.5 }}>
            Applies instantly
          </span>
        </div>
        <div className="sliders">
          <Slider label="Voice" value={sp.voice} min={0} max={1} onChange={(v) => set({ voice: v })} hint="The singing melody, in the melody hand" />
          <Slider label="Instruments" value={sp.instrument} min={0} max={1} onChange={(v) => set({ instrument: v })} hint="Brass, strings, guitar and synths, in the melody hand when nobody sings" />
          <Slider label="Bass" value={sp.bass} min={0} max={1} onChange={(v) => set({ bass: v })} hint="The bass line, in the other hand" />
          <Slider label="Drums" value={sp.drums} min={0} max={1} onChange={(v) => set({ drums: v })} hint="Drum hits as short taps, in both hands" />
        </div>
      </div>
      <div className="card">
        <div className="card-head">
          <h3>Detail</h3>
        </div>
        <div className="sliders">
          <Slider
            label="Melody"
            value={sp.steps}
            min={0}
            max={1}
            format={(v) => (v < 0.34 ? "Exact pitch" : v > 0.66 ? "Note steps" : "Balanced")}
            onChange={(v) => set({ steps: v })}
            hint="Follow every slide and vibrato of the voice, or jump cleanly from note to note"
          />
          <Slider
            label="Instrument texture"
            value={sp.instrument_texture}
            min={0}
            max={1}
            format={(v) => (v < 0.05 ? "Smooth" : v > 0.66 ? "Rough" : "Grainy")}
            onChange={(v) => set({ instrument_texture: v })}
            hint="Smooth like the voice, or rough so instruments stand apart from it"
          />
          <div className="setting" style={{ padding: "4px 0 0", border: "none" }}>
            <div className="setting-text">
              <div className="setting-title">Wait until a song is ready</div>
              <div className="setting-sub">
                {sp.wait_until_ready
                  ? "A new song starts once Song mode has prepared it."
                  : "A new song starts right away and feels like Hybrid until it's prepared."}
              </div>
            </div>
            <Toggle label="Wait until a song is ready" on={sp.wait_until_ready} onChange={(v) => set({ wait_until_ready: v })} />
          </div>
        </div>
      </div>
      {/* HT-Demucs may not be shared: the choice is for development builds only. */}
      {import.meta.env.DEV && <Separation />}
    </>
  );
}
