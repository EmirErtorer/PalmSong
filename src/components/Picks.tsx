// The choices that show in more than one place: the mode, Song mode's focus
// and the triggers' effect.
import { updateParams, updateSettings } from "../lib/store";
import { SONG_DEFAULTS, type FeelMode, type Settings, type SongFocus } from "../lib/types";
import { Segmented } from "./Controls";

/** Song mode needs a prepared song, so it isn't there for live sound. */
export const ModePicker = ({ id, value, live, big }: { id: string; value: FeelMode; live: boolean; big?: boolean }) => (
  <Segmented
    id={id}
    big={big}
    hot
    value={value}
    options={[
      ...(live ? [] : [{ value: "song" as const, label: "Song" }]),
      { value: "subwoofer", label: "Subwoofer" },
      { value: "beat", label: "Beat" },
      { value: "hybrid", label: "Hybrid" },
    ]}
    onChange={(mode) => updateParams((p) => ({ ...p, mode }))}
  />
);

/** The part of the song that's felt. */
export const FocusPicker = ({ id, value }: { id: string; value: SongFocus }) => (
  <Segmented<SongFocus>
    id={id}
    value={value}
    options={[
      { value: "all", label: "All" },
      { value: "voice", label: "Voice" },
      { value: "instrument", label: "Instr." },
      { value: "bass", label: "Bass" },
      { value: "drums", label: "Drums" },
    ]}
    onChange={(focus) => updateParams((p) => ({ ...p, song: { ...SONG_DEFAULTS, ...p.song, focus } }))}
  />
);

export const TriggerPicker = ({ id, value }: { id: string; value: Settings["triggers"]["mode"] }) => (
  <Segmented
    id={id}
    value={value}
    options={[
      { value: "off", label: "Off" },
      { value: "downbeats", label: "Pulse" },
      { value: "tension", label: "Build" },
      { value: "both", label: "Both" },
    ]}
    onChange={(mode) => updateSettings((s) => ({ ...s, triggers: { ...s.triggers, mode } }))}
  />
);
