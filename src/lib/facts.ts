// What PalmSong knows about each song from work already done (tempo, drive,
// singing, words and their language), by file. Filled as songs are played,
// prepared and given words; see crates/engine/src/facts.rs.
import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";

export interface Facts {
  tempo: number | null;
  /** Drum hits per second on the drum part (prepared songs). */
  drums: number | null;
  loudness: number | null;
  /** Share of the song with a voice (prepared songs). */
  singing: number | null;
  ready: boolean;
  lang: string | null;
  words: string | null;
  translations: string[];
  /** Where the words come from; null when the song has none. */
  words_from: "file" | "tags" | "written" | null;
  /** The words have times of their own. */
  timed: boolean;
  /** Languages of translation .lrc files next to the song. */
  lrc_translations: string[];
}

export type FactsMap = Record<string, Facts>;

let facts: FactsMap = {};
let started = false;
const subs = new Set<() => void>();

async function load() {
  try {
    facts = (await api.songFacts()) ?? {};
  } catch {
    return;
  }
  energyCache = null;
  subs.forEach((f) => f());
}

function start() {
  if (started) return;
  started = true;
  load();
  listen("facts", load);
  // New songs or new words: the backend looks again after a quiet moment.
  listen("library", () => api.songFactsRefresh());
}

function subscribe(f: () => void) {
  start();
  subs.add(f);
  return () => subs.delete(f);
}

/** Call `f` whenever the facts change. */
export function onFacts(f: () => void) {
  return subscribe(f);
}

/** All the facts; the page redraws when they change. */
export function useFacts(): FactsMap {
  return useSyncExternalStore(subscribe, () => facts);
}

export const factsNow = () => {
  start();
  return facts;
};

let energyCache: Map<string, number> | null = null;

/** How driven a song is next to the rest of the library, 0 (calmest) to 1
 * (most driven), ranked. Drum hits on the drum part tell it best (prepared
 * songs); loudness and tempo do for songs only analysed. */
export function energyOf(path: string): number | null {
  if (!energyCache) {
    const known = Object.entries(facts).filter(([, f]) => f.tempo != null || f.drums != null);
    const rank = (pick: (f: Facts) => number | null) => {
      const sorted = known
        .map(([, f]) => pick(f))
        .filter((v): v is number => v != null)
        .sort((a, b) => a - b);
      return (v: number) => {
        let lo = 0;
        let hi = sorted.length;
        while (lo < hi) {
          const mid = (lo + hi) >> 1;
          if (sorted[mid] < v) lo = mid + 1;
          else hi = mid;
        }
        return sorted.length > 1 ? lo / (sorted.length - 1) : 0.5;
      };
    };
    const drums = rank((f) => f.drums);
    const loud = rank((f) => f.loudness);
    const tempo = rank((f) => f.tempo);
    energyCache = new Map(
      known.map(([p, f]) => {
        const l = f.loudness != null ? loud(f.loudness) : 0.5;
        const t = f.tempo != null ? tempo(f.tempo) : 0.5;
        return [p, f.drums != null ? 0.6 * drums(f.drums) + 0.25 * l + 0.15 * t : 0.7 * l + 0.3 * t];
      }),
    );
  }
  return energyCache.get(path) ?? null;
}

/** Language names for the codes facts use. */
export function langName(code: string): string {
  try {
    return new Intl.DisplayNames(["en"], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}
