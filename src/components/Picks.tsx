// The choices that show in more than one place: the mode, Song mode's focus
// and the triggers' effect.
import { updateParams, updateSettings } from "../lib/store";
import { SONG_DEFAULTS, type FeelMode, type Settings, type SongFocus } from "../lib/types";
import { Segmented } from "./Controls";
import { tx } from "../i18n";

/** Song mode needs a prepared song, so it isn't there for live sound. */
export const ModePicker = ({ id, value, live, big }: { id: string; value: FeelMode; live: boolean; big?: boolean }) => (
  <Segmented
    id={id}
    big={big}
    hot
    value={value}
    options={[
      ...(live ? [] : [{ value: "song" as const, label: tx("Song") }]),
      { value: "subwoofer", label: tx("Subwoofer") },
      { value: "beat", label: tx("Beat") },
      { value: "hybrid", label: tx("Hybrid") },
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
      { value: "all", label: tx("All") },
      { value: "voice", label: tx("Voice") },
      { value: "instrument", label: tx("Instr.") },
      { value: "bass", label: tx("Bass") },
      { value: "drums", label: tx("Drums") },
    ]}
    onChange={(focus) => updateParams((p) => ({ ...p, song: { ...SONG_DEFAULTS, ...p.song, focus } }))}
  />
);

export const TriggerPicker = ({ id, value }: { id: string; value: Settings["triggers"]["mode"] }) => (
  <Segmented
    id={id}
    value={value}
    options={[
      { value: "off", label: tx("Off") },
      { value: "downbeats", label: tx("Pulse") },
      { value: "tension", label: tx("Build") },
      { value: "both", label: tx("Both") },
    ]}
    onChange={(mode) => updateSettings((s) => ({ ...s, triggers: { ...s.triggers, mode } }))}
  />
);
