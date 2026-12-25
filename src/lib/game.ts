// Play along: what the engine sends while a game runs.
import { tx } from "../i18n";
export type Difficulty = "easy" | "medium" | "hard" | "expert";
/** What to play: the drums, the drums and the instruments, the instruments or the voice. */
export type Parts = "drums" | "band" | "instruments" | "voice";
export type Judgment = "perfect" | "great" | "good" | "miss";

export interface Note {
  time: number;
  lane: number;
  hold: number;
  part: "kick" | "snare" | "hat" | "voice" | "instrument";
}

export interface Score {
  score: number;
  combo: number;
  max_combo: number;
  perfect: number;
  great: number;
  good: number;
  miss: number;
  multiplier: number;
  accuracy: number;
}

export interface Best {
  score: number;
  accuracy: number;
  grade: string;
  maxCombo: number;
}

export interface Results {
  score: Score;
  grade: string;
  difficulty: Difficulty;
  parts: Parts;
  title: string;
  trackId: string;
  notes: number;
}

export interface Over {
  results: Results;
  best: Best | null;
  newBest: boolean;
}

export interface Hit {
  index: number;
  lane: number;
  judgment: Judgment;
  /** Press minus note, positive is late; null for a miss. */
  error_ms: number | null;
}

export interface Chart {
  notes: Note[];
  difficulty: Difficulty;
  /** What's played: the instruments in a song without drums. */
  parts: Parts;
  tempo: number;
  duration: number;
  title: string;
  start: number;
  beats: number[];
  downbeats: number[];
  /** How far off Perfect, Great and Good may be (ms). */
  windows: [number, number, number];
}

export type GameEvent =
  | { type: "preparing" }
  | ({ type: "chart" } & Chart)
  | { type: "state"; time: number; at_ms: number; playing: boolean; score: Score }
  | { type: "paused"; paused: boolean; no_controller: boolean }
  | { type: "quit" }
  | { type: "learned"; offset_ms: number }
  | { type: "judgment"; hit: Hit; score: Score }
  | { type: "press"; lane: number; down: boolean }
  | { type: "error"; message: string };

export const DIFFICULTIES: { id: Difficulty; label: string; about: string }[] = [
  { id: "easy", label: tx("Easy"), about: tx("The main notes. One button at a time.") },
  { id: "medium", label: tx("Medium"), about: tx("More notes, closer together.") },
  { id: "hard", label: tx("Hard"), about: tx("Nearly every note, often close together.") },
  { id: "expert", label: tx("Expert"), about: tx("Every clear note, as fast as the song.") },
];

export const PARTS: { id: Parts; label: string; about: string }[] = [
  { id: "drums", label: tx("Drums"), about: tx("Kick and snare, with hi-hats and cymbals between them.") },
  { id: "band", label: tx("Drums + instruments"), about: tx("Kick and snare, with the instruments between them.") },
  { id: "instruments", label: tx("Instruments"), about: tx("Guitars, keys and strings on all four, from low to high.") },
  { id: "voice", label: tx("Voice"), about: tx("The singing on all four, from low to high.") },
];

export const partsName = (p: Parts) => PARTS.find((x) => x.id === p)!.label;
export const difficultyName = (d: Difficulty) => DIFFICULTIES.find((x) => x.id === d)!.label;
