// Song mode's side panel: what state the current song is in (model download,
// preparing, ready, problem) and the controls for each layer.
import { api } from "../lib/api";
import { openPicker, setState, updateParams, updateSettings, useStore } from "../lib/store";
import { SONG_DEFAULTS, type SeparationModel, type SongParams } from "../lib/types";
import { Segmented, Slider, Toggle } from "../components/Controls";
import { FoldCard, pick, type Resets } from "../components/FoldCard";
import { FocusPicker } from "../components/Picks";
import { howFar, whyStopped } from "../lib/downloads";
import { percent, tx } from "../i18n";

const NOTE = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
export function noteName(m: number) {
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
  start: tx("Getting ready"),
  decode: tx("Reading the file"),
  separate: tx("Separating voice, instruments, bass and drums"),
  melody: tx("Following the voice"),
  instrument: tx("Following the instruments"),
  lyrics: tx("Writing the lyrics"),
  translate: tx("Translating the lyrics"),
  singers: tx("Telling the singers apart"),
};

/** Asks for the download that splits songs into their parts. */
export function ModelSetup({ game = false }: { game?: boolean }) {
  const model = useStore((s) => s.model);
  const size = Math.round(model?.sizeMb ?? 166);
  return (
    <div className="card song-status">
      <div className="card-head">
        <h3>{game ? tx("One-time setup") : tx("Song mode needs a model")}</h3>
      </div>
      <div className="muted" style={{ fontSize: 13 }}>{game
          ? tx("To find the notes, Play along uses a {size} MB download to split songs into parts. Nothing is uploaded.", { size })
          : tx("It splits songs into voice, instruments, bass and drums on this computer. {size} MB, downloaded once.", { size })}</div>
      <div className="setting-sub source">{tx("{model} by {maker}, from {site}", { model: "Spleeter", maker: "Deezer", site: "Hugging Face" })}</div>
      {model?.downloading ? (
        <div className="col" style={{ gap: 6, marginTop: 12 }}>
          <ProgressBar value={model.progress} />
          <span className="faint tabular" style={{ fontSize: 12 }}>{howFar(model)}</span>
        </div>
      ) : (
        <>
          {model?.error && (
            <div className="err-text" style={{ marginTop: 10 }}>
              {whyStopped(model)}
            </div>
          )}
          <button className="btn primary" style={{ marginTop: 12 }} onClick={() => api.modelDownload()}>
            {model?.error ? tx("Try again") : tx("Download ({size} MB)", { size })}
          </button>
        </>
      )}
    </div>
  );
}

function SongStatus() {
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

  if (!model?.installed) return <ModelSetup />;
  if (!track) {
    return (
      <div className="card song-status">
        <div className="card-head">
          <h3>{tx("Song mode")}</h3>
        </div>
        <div className="muted" style={{ fontSize: 13 }}>{tx("Pick a song. Voice in one hand, bass in the other, drums in both.")}</div>
        <button className="btn primary" style={{ marginTop: 12 }} onClick={() => openPicker(true)}>{tx("Choose a song")}</button>
      </div>
    );
  }
  // A prepared song can still get its words; that shows beside the words.
  if (building && !song) {
    return (
      <div className="card song-status">
        <div className="card-head">
          <h3>{tx("Preparing this song")}</h3>
          <span className="faint tabular">{percent(building.progress)}</span>
        </div>
        <ProgressBar value={building.progress} />
        <div className="faint" style={{ fontSize: 12, marginTop: 8 }}>{tx("{step}. Takes about a third of the song's length, once per song.", { step: STAGE[building.stage] ?? building.stage })}{" "}
          {player?.waiting_for_song ? tx("The song starts by itself when it's ready.") : tx("Until it's ready it feels like Hybrid.")}</div>
      </div>
    );
  }
  if (error) {
    return (
      <div className="card song-status">
        <div className="card-head">
          <h3>{tx("Couldn't prepare this song")}</h3>
        </div>
        <div className="err-text">{error}</div>
        <button className="btn" style={{ marginTop: 12 }} onClick={() => api.songRetry()}>{tx("Try again")}</button>
      </div>
    );
  }
  // Ready: the song facts card says so.
  if (song) return null;
  return (
    <div className="card song-status">
      <div className="card-head">
        <h3>{tx("Waiting to prepare")}</h3>
      </div>
      <div className="faint" style={{ fontSize: 12 }}>{tx("This song hasn't been prepared for Song mode yet.")}</div>
      <button className="btn" style={{ marginTop: 12 }} onClick={() => api.songRetry()}>{tx("Prepare now")}</button>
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
    <FoldCard id="splitting" title={tx("Splitting songs")}>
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
        <div className="faint" style={{ fontSize: 12 }}>{model === "spleeter" ? tx("Fast and free to share. Separates a little less cleanly. 157 MB.") : tx("Cleaner, but slower, and only for testing: its licence doesn't allow sharing PalmSong with it. 166 MB.")}{" "}
          {tx("Songs prepared with one stay prepared when you switch back.")}</div>
      </div>
    </FoldCard>
  );
}

/** Whether a new song waits until Song mode has prepared it, and for its lyrics. */
export function WaitUntilReady() {
  const sp = { ...SONG_DEFAULTS, ...useStore((s) => s.settings?.params.song) };
  const lyrics = useStore((s) => !!s.settings?.writeLyrics);
  const set = (patch: Partial<SongParams>) => updateParams((p) => ({ ...p, song: { ...SONG_DEFAULTS, ...p.song, ...patch } }));
  const wait = sp.wait_until_ready;
  return (
    <>
      <div className="setting wait-ready">
        <div className="setting-text">
          <div className="setting-title">{tx("Wait until a song is ready")}</div>
          <div className="setting-sub">
            {wait ? tx("A new song starts once Song mode has prepared it.") : tx("A new song starts right away and feels like Hybrid until it's prepared.")}
          </div>
        </div>
        <Toggle label={tx("Wait until a song is ready")} on={wait} onChange={(v) => set({ wait_until_ready: v })} />
      </div>
      {wait && lyrics && (
        <div className="setting wait-ready">
          <div className="setting-text">
            <div className="setting-title">{tx("Wait for its lyrics too")}</div>
            <div className="setting-sub">
              {sp.wait_for_lyrics ? tx("It starts with its lyrics in time.") : tx("It starts without them; they appear when they're done. Best on a slower computer.")}
            </div>
          </div>
          <Toggle label={tx("Wait for its lyrics too")} on={sp.wait_for_lyrics} onChange={(v) => set({ wait_for_lyrics: v })} />
        </div>
      )}
    </>
  );
}

const FOCUS_NAME = { voice: tx("Voice"), instrument: tx("Instruments"), bass: tx("Bass"), drums: tx("Drums") };
const ONLY = {
  voice: tx("Only the voice, in both hands."),
  instrument: tx("Only the instruments, in both hands."),
  bass: tx("Only the bass, in both hands."),
  drums: tx("Only the drums, in both hands."),
};

export function SongControls() {
  const params = useStore((s) => s.settings!.params);
  const sp: SongParams = { ...SONG_DEFAULTS, ...params.song };
  const set = (patch: Partial<SongParams>) => updateParams((p) => ({ ...p, song: { ...SONG_DEFAULTS, ...p.song, ...patch } }));
  const part = (...names: (keyof SongParams)[]): Resets => ({ now: pick(sp, ...names), usual: pick(SONG_DEFAULTS, ...names), set });
  return (
    <>
      <SongStatus />
      <FoldCard
        id="focus"
        title={tx("What you feel")}
        summary={`${sp.focus === "all" ? tx("Everything") : FOCUS_NAME[sp.focus]} · ${sp.rich ? tx("Rich") : tx("Simple")}`}
        resets={part("focus", "rich", "melody_hand")}
      >
        <div className="col" style={{ gap: 12 }}>
          <span className="slider-label">{tx("Focus")}</span>
          <div className="seg-full" style={{ marginTop: -6 }}>
            <FocusPicker id="song-focus" value={sp.focus} />
          </div>
          <div className="faint" style={{ fontSize: 12, marginTop: -4 }}>
            {sp.focus === "all"
              ? tx("Pick one part to feel it on its own.")
              : ONLY[sp.focus]}
          </div>
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">{tx("Style")}</span>
            <Segmented
              id="song-style"
              value={sp.rich ? "rich" : "simple"}
              options={[
                { value: "simple", label: tx("Simple") },
                { value: "rich", label: tx("Rich") },
              ]}
              onChange={(v) => set({ rich: v === "rich" })}
            />
          </div>
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">{tx("Melody hand")}</span>
            <Segmented
              id="song-hand"
              value={sp.melody_hand}
              options={[
                { value: "left", label: tx("Left") },
                { value: "right", label: tx("Right") },
                { value: "both", label: tx("Both") },
              ]}
              onChange={(melody_hand) => set({ melody_hand })}
            />
          </div>
        </div>
      </FoldCard>
      <FoldCard id="layers" startsFolded title={tx("Layers")} resets={part("voice", "instrument", "bass", "drums")}>
        <div className="sliders">
          <Slider label={tx("Voice")} value={sp.voice} min={0} max={1} onChange={(v) => set({ voice: v })} hint={tx("The singing melody, in the melody hand")} />
          <Slider label={tx("Instruments")} value={sp.instrument} min={0} max={1} onChange={(v) => set({ instrument: v })} hint={tx("Brass, strings, guitar and synths, in the melody hand when nobody sings")} />
          <Slider label={tx("Bass")} value={sp.bass} min={0} max={1} onChange={(v) => set({ bass: v })} hint={tx("The bass line, in the other hand")} />
          <Slider label={tx("Drums")} value={sp.drums} min={0} max={1} onChange={(v) => set({ drums: v })} hint={tx("Drum hits as short taps, in both hands")} />
        </div>
      </FoldCard>
      <FoldCard id="detail" startsFolded title={tx("Detail")} resets={part("drum_room", "drum_sound", "syllables", "dynamics", "steps", "instrument_texture")}>
        <div className="sliders">
          <Slider
            label={tx("Room for the drums")}
            value={sp.drum_room}
            min={0}
            max={1}
            onChange={(v) => set({ drum_room: v })}
            hint={tx("How much other parts quieten on drum hits")}
          />
          <Slider
            label={tx("Drum sound")}
            value={sp.drum_sound}
            min={0}
            max={1}
            format={(v) => (v < 0.05 ? tx("Taps") : v > 0.95 ? tx("The song's own") : percent(v))}
            onChange={(v) => set({ drum_sound: v })}
            hint={tx("Same tap for every drum, or match each one")}
          />
          <Slider
            label={tx("Syllables")}
            value={sp.syllables}
            min={0}
            max={1}
            onChange={(v) => set({ syllables: v })}
            hint={tx("How clearly each note starts")}
          />
          <Slider
            label={tx("Quiet and loud")}
            value={sp.dynamics}
            min={0}
            max={1}
            onChange={(v) => set({ dynamics: v })}
            hint={tx("Difference between quiet and loud parts")}
          />
          <Slider
            label={tx("Melody")}
            value={sp.steps}
            min={0}
            max={1}
            format={(v) => (v < 0.34 ? tx("Exact pitch") : v > 0.66 ? tx("Note steps") : tx("Balanced"))}
            onChange={(v) => set({ steps: v })}
            hint={tx("Follow the voice smoothly or note by note")}
          />
          <Slider
            label={tx("Instrument texture")}
            value={sp.instrument_texture}
            min={0}
            max={1}
            format={(v) => (v < 0.05 ? tx("Smooth") : v > 0.66 ? tx("Rough") : tx("Grainy"))}
            onChange={(v) => set({ instrument_texture: v })}
            hint={tx("Rough makes instruments easier to tell from the voice")}
          />
        </div>
      </FoldCard>
      {/* HT-Demucs may not be shared: the choice is for development builds only. */}
      {import.meta.env.DEV && <Separation />}
    </>
  );
}
