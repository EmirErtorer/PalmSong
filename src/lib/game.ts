// Play along: what the engine sends while a game runs.
export type Difficulty = "easy" | "medium" | "hard" | "expert";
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
  { id: "easy", label: "Easy", about: "The main beat and the start of each line. One button at a time." },
  { id: "medium", label: "Medium", about: "More of the beat and the tune, with some long notes." },
  { id: "hard", label: "Hard", about: "Nearly every hit, often two buttons at once." },
  { id: "expert", label: "Expert", about: "Everything the song has, hi-hats too." },
];

export const difficultyName = (d: Difficulty) => DIFFICULTIES.find((x) => x.id === d)!.label;
