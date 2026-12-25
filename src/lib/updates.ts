// Whether there's a newer PalmSong, and getting it. The app asks GitHub once
// a day at most; this says when to look and keeps the answer for the window.
import { api, on } from "./api";
import { getState, setState, toast } from "./store";
import type { Update } from "./types";
import { fromRust, tx } from "../i18n";

const EVERY = 3 * 3600 * 1000;

/** What this window keeps: favourites, plays and how things are shown. */
export const kept = () => Object.fromEntries(Object.entries(localStorage).filter(([k]) => k.startsWith("palmsong.")));

/** Looks now, and again every few hours while the app stays open. */
export function startLookingForUpdates() {
  const look = () => api.updateLook(false).then((update) => (setState({ update }), update));
  api
    .updateArrived()
    .then((a) => a && (a.ok ? toast(tx("PalmSong is updated to {version}", { version: a.version })) : toast(tx("Update failed. Nothing was changed."), "error")))
    .catch(() => {});
  look().then(pointOut).catch(() => {});
  const t = setInterval(() => look().catch(() => {}), EVERY);
  const un = on.update((update) => setState({ update }));
  return () => {
    clearInterval(t);
    un.then((f) => f());
  };
}

/** Once for each stable version, when PalmSong opens: never over a game, the
 *  welcome, a question or a full screen. Those get it the next time. */
async function pointOut(u: Update) {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const full = await getCurrentWindow().isFullscreen().catch(() => false);
  const s = getState();
  if (!u.newer?.tell || full || !newerVersion(s) || s.playing || s.askFlash || s.picker || s.confirm || s.settings?.welcomed === false) return;
  setState({ updateOpen: true });
  api.updateTold().then((update) => setState({ update })).catch(() => {});
}

/** Asked for: always says how it went. */
export async function checkForUpdates() {
  try {
    const update = await api.updateLook(true);
    setState({ update, updateOpen: !!update.newer });
    if (update.newer) api.updateTold().catch(() => {});
    else toast(tx("PalmSong {version} is the newest version", { version: update.version }));
  } catch (e) {
    toast(fromRust(e), "error");
  }
}

export const getUpdate = () => api.updateGet().catch((e) => toast(fromRust(e), "error"));

/** Swaps the app and starts it again. Comes back only when that fails, with
 *  why. */
export const installUpdate = (): Promise<string | null> => api.updateInstall(kept()).then(() => null).catch(String);

/** A newer version to point out, unless looking for them is off. */
export const newerVersion = (s = getState()) => (s.settings?.lookForUpdates === false ? null : s.update?.newer ?? null);
