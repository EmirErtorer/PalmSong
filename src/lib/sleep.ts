// The sleep timer: stop the music after some minutes, or when the song
// playing now ends.
import { useSyncExternalStore } from "react";
import { api } from "./api";
import { getState, subscribe, toast } from "./store";
import { tx, txn } from "../i18n";

type Sleep = { until: number } | { song: string } | null;

let timer: Sleep = null;
let version = 0;
const listeners = new Set<() => void>();
const changed = () => {
  version++;
  listeners.forEach((l) => l());
};

function stop() {
  timer = null;
  changed();
  api.transport("pause");
  toast(tx("Sleep timer: the music stopped"));
}

/** Minutes from now, "song" for the end of this song, or null to turn it off. */
export function setSleep(what: number | "song" | null) {
  const id = getState().player?.track?.id;
  if (typeof what === "number") timer = { until: Date.now() + what * 60_000 };
  else timer = what === "song" && id ? { song: id } : null;
  changed();
  if (what != null) toast(what === "song" ? tx("The music stops when this song ends") : txn(what, "The music stops in {n} minute", "The music stops in {n} minutes"));
}

// Minutes: checked every few seconds. End of song: just before it ends,
// or as soon as another song starts.
setInterval(() => {
  if (timer && "until" in timer && Date.now() >= timer.until) stop();
  else if (timer) changed();
}, 5000);
subscribe(() => {
  if (!timer || !("song" in timer)) return;
  const p = getState().player;
  if (!p?.track) return;
  if (p.track.id !== timer.song || (p.duration > 0 && p.position >= p.duration - 0.8)) stop();
});

/** The timer and the minutes left (rounded up), re-rendering as it runs. */
export function useSleep(): { on: boolean; song: boolean; left: number | null } {
  useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    () => version,
  );
  if (!timer) return { on: false, song: false, left: null };
  if ("song" in timer) return { on: true, song: true, left: null };
  return { on: true, song: false, left: Math.max(1, Math.ceil((timer.until - Date.now()) / 60_000)) };
}
