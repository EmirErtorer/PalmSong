// Whether there's a newer PalmSong. The app asks GitHub once a day at most;
// this only says when to look and keeps the answer for the window.
import { api } from "./api";
import { getState, setState, toast } from "./store";

const EVERY = 3 * 3600 * 1000;

/** Looks now, and again every few hours while the app stays open. */
export function startLookingForUpdates() {
  const look = () => api.updateLook(false).then((update) => setState({ update })).catch(() => {});
  look();
  const t = setInterval(look, EVERY);
  return () => clearInterval(t);
}

/** Asked for: always says how it went. */
export async function checkForUpdates() {
  try {
    const update = await api.updateLook(true);
    setState({ update });
    toast(update.newer ? `PalmSong ${update.newer} is out` : `PalmSong ${update.version} is the newest version`);
  } catch (e) {
    toast(String(e), "error");
  }
}

/** A newer version to point out, unless looking for them is off. */
export const newerVersion = (s = getState()) => (s.settings?.lookForUpdates === false ? null : s.update?.newer ?? null);
