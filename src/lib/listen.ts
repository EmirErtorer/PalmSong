// Playing along with other apps: what to say about it, and starting it.
import { api } from "./api";
import { getState, setState, toast, type AppState } from "./store";
import type { FeelMode, ListenSettings, ListenStatus } from "./types";

/** Start listening, or change what's listened to. Without a choice, the one
 * from last time. */
export function startListening(patch: Partial<ListenSettings> = {}) {
  const s = getState().settings;
  if (!s) return;
  const listen = { app: null, hold: false, ...s.listen, ...patch };
  setState({ settings: { ...s, listen } });
  api.listenStart(listen).catch((e) => toast(`Couldn't listen: ${e}`, "error"));
}

export const listenTitle = (l: ListenStatus) => l.app ?? "Any sound on this Mac";

export function listenText(l: ListenStatus): string {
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
