// Playing along with other apps: what to say about it, and starting it.
import { api } from "./api";
import { getState, setState, toast, type AppState } from "./store";
import type { FeelMode, ListenSettings, ListenStatus, OtherSong } from "./types";
import { thisComputer } from "./os";

/** Start listening, or change what's listened to. Without a choice, the one
 * from last time. */
export function startListening(patch: Partial<ListenSettings> = {}) {
  const s = getState().settings;
  if (!s) return;
  const listen = { app: null, hold: false, ...s.listen, ...patch };
  setState({ settings: { ...s, listen } });
  api.listenStart(listen).catch((e) => toast(`Couldn't listen: ${e}`, "error"));
}

export const listenTitle = (l: ListenStatus, o: OtherSong | null) => o?.title ?? l.app ?? `Any sound on ${thisComputer}`;

/** Under the title: who it's by, unless there's something to say. */
export const listenLine = (l: ListenStatus, o: OtherSong | null) =>
  o && l.state !== "deaf" && l.state !== "failed" ? [o.artist, o.app].filter(Boolean).join(" · ") : listenText(l, o);

export function listenText(l: ListenStatus, o: OtherSong | null): string {
  if (l.state === "quiet" && o) return o.playing ? `Silent right now in ${o.app}` : `Paused in ${o.app}`;
  switch (l.state) {
    case "starting":
      return "Starting…";
    case "hearing":
      return "Following along live";
    case "quiet":
      return l.app ? "Play something in it" : "Play something in any app";
    case "noApp":
      return "Open it and play something";
    case "deaf":
      return "No sound gets through";
    case "failed":
      return "Can't listen right now";
    default:
      return "";
  }
}

/** The mode that's felt now. Song mode needs the whole song first, so other
 * apps' sound feels like Hybrid. */
export function feltMode(s: AppState): FeelMode {
  const mode = s.settings?.params.mode ?? "song";
  return mode === "song" && s.player?.listening ? "hybrid" : mode;
}
