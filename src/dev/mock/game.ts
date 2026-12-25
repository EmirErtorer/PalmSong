// A game of Play along that plays itself.
import { emit } from "@tauri-apps/api/event";
import type { Chart, Difficulty, Note, Parts } from "../../lib/game";
import { params } from "./params";

// ?game=10 ends it after 10 s, ?grade=0.4 plays worse.
export const game: { timer?: number; paused: boolean; time: number } = { paused: false, time: 0 };
export function simulateGame(difficulty: Difficulty, parts: Parts) {
  clearInterval(game.timer);
  const beat = 60 / 129;
  const duration = Number(params.get("game") ?? 200);
  const notes: Note[] = [];
  const add = (b: number, lane: number, part: Note["part"], hold = 0) => notes.push({ time: 0.5 + b * beat, lane, hold: hold * beat, part });
  for (let bar = 0; bar < duration / beat / 4 - 2; bar++) {
    const b = bar * 4;
    if (bar % 12 === 9) continue;
    if (parts === "instruments" || parts === "voice") {
      const part = parts === "voice" ? "voice" : "instrument";
      [0, 2, 3, 1].forEach((lane, i) => add(b + i * (difficulty === "easy" ? 1 : 0.5), lane, part));
      add(b + 3, bar % 4, part, bar % 2 ? 0.8 : 0);
      continue;
    }
    add(b, 0, "kick");
    add(b + 1, 3, "snare");
    if (difficulty !== "easy") add(b + 2, 0, "kick");
    add(b + 3, 3, "snare");
    if (parts === "drums") {
      if (difficulty === "easy") continue;
      add(b + 1.5, 2, "hat");
      add(b + 3.5, 2, "hat");
      if (difficulty !== "medium") add(b + 0.5, 1, "hat");
      if (difficulty !== "medium") add(b + 2.5, 1, "hat");
      continue;
    }
    if (bar % 2) add(b + 1.5, 1 + (bar % 4 === 1 ? 1 : 0), "instrument");
    if (bar % 4 === 2) add(b, 2, "instrument", 2.4);
    if (bar % 4 === 3) add(b + 2.5, 1, "instrument");
  }
  notes.sort((x, y) => x.time - y.time);
  const beats = Array.from({ length: Math.floor(duration / beat) }, (_, i) => 0.5 + i * beat);
  const windows: Chart["windows"] = [75, 135, 200];
  emit("game", { type: "chart", notes, difficulty, parts, tempo: 129, duration, title: "Bags of Water", start: 0, beats, downbeats: beats.filter((_, i) => i % 4 === 0), windows });
  const score = { score: 0, combo: 0, max_combo: 0, perfect: 0, great: 0, good: 0, miss: 0, multiplier: 1, accuracy: 1 };
  const luck = Number(params.get("grade") ?? 1);
  let next = 0;
  let last = performance.now();
  Object.assign(game, { paused: false, time: -3 });
  game.timer = window.setInterval(() => {
    const t = performance.now();
    if (!game.paused) game.time += (t - last) / 1000;
    last = t;
    while (next < notes.length && notes[next].time < game.time) {
      const { lane, hold } = notes[next];
      const r = Math.random() / luck;
      const judgment = r < 0.6 ? "perfect" : r < 0.85 ? "great" : r < 0.96 ? "good" : "miss";
      const error_ms = judgment === "miss" ? null : (Math.random() < 0.5 ? -1 : 1) * ({ perfect: 0, great: 75, good: 135 }[judgment] + Math.random() * 60);
      score[judgment]++;
      score.combo = judgment === "miss" ? 0 : score.combo + 1;
      score.max_combo = Math.max(score.max_combo, score.combo);
      score.multiplier = 1 + Math.min(3, Math.floor(score.combo / 10));
      score.score += { perfect: 100, great: 80, good: 50, miss: 0 }[judgment] * score.multiplier;
      score.accuracy = (score.perfect + score.great * 0.8 + score.good * 0.5) / (next + 1);
      if (error_ms != null) emit("game", { type: "press", lane, down: true });
      emit("game", { type: "judgment", hit: { index: next, lane, judgment, error_ms }, score: { ...score } });
      setTimeout(() => emit("game", { type: "press", lane, down: false }), Math.max(80, hold * 1000));
      next++;
    }
    emit("game", { type: "state", time: game.time, at_ms: t, playing: !game.paused, score: { ...score } });
    if (game.time < duration) return;
    clearInterval(game.timer);
    const grade = score.accuracy >= 0.95 ? "S" : score.accuracy >= 0.87 ? "A" : score.accuracy >= 0.75 ? "B" : score.accuracy >= 0.6 ? "C" : "D";
    emit("game-over", { results: { score, grade, difficulty, parts, title: "Bags of Water", trackId: "t1", notes: notes.length }, best: null, newBest: luck === 1 });
  }, 33);
}
