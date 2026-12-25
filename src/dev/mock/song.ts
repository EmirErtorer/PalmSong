// What the one playing song answers: its picture, words and facts.
import type { Lyrics, Picture } from "../../lib/types";
import { library } from "./library";
import { params } from "./params";

/** A real song's picture (`doctor picture`) can be put in its place. */
export function picture(): Picture {
  const real = (window as { songPicture?: Picture }).songPicture;
  if (real) return real;
  const spb = 60 / 129;
  const beats = Array.from({ length: Math.floor(235 / spb) }, (_, i) => i * spb);
  const drums: [number, number, number][] = [];
  beats.forEach((b, i) => {
    drums.push([b, i % 2 ? 2 | 4 : 1 | 8, i % 4 ? 0.7 : 1]);
    drums.push([b + spb / 2, 4, 0.4]);
  });
  const tune = [64, 67, 69, 67, 64, 62, 60, 62, 64, 64, 67, 72, 71, 69, 67];
  const voice: [number, number, number, number][] = [];
  const instrument: [number, number, number, number][] = [];
  for (let t = 8; t < 230; t += spb * 16) {
    tune.forEach((m, k) => {
      const s = t + k * spb * 0.75;
      voice.push([s, s + spb * 0.65, m + (k % 3) * 0.1, 0.5 + 0.4 * Math.sin(k)]);
    });
    for (let k = 0; k < 8; k++) instrument.push([t + k * spb * 2, t + k * spb * 2 + spb * 1.8, 72 + ((k * 5) % 7), 0.5]);
  }
  return {
    duration: 235,
    voice,
    instrument,
    voice_range: [60, 72],
    instrument_range: [72, 79],
    drums,
    beats,
    downbeats: beats.filter((_, i) => i % 4 === 0),
    // Plucked and held notes, and a rest now and then.
    bass: Array.from({ length: 235 * 50 }, (_, i) => {
      const [loud, held] = [[1, 0.5], [0.6, 0.1], [0.8, 0.3], [0, 0], [0.5, 0.2]][Math.floor(i / 75) % 5];
      return Math.round(255 * loud * Math.exp(-Math.max(0, (i % 75) / 50 - held) * 6));
    }),
    sections: [[0, 60, 0.4], [60, 120, 0.9], [120, 235, 0.6]],
    has_notes: true,
    // Every kind of caption once, a few seconds apart (?captions=0 for none).
    captions:
      params.get("captions") === "0"
        ? []
        : (["fadeIn", "drumsIn", "buildUp", "drop", "instrumental", "solo", "silence", "voiceAlone", "drumsOut", "fadeOut"] as const).flatMap((cue, i) => [0, 1, 2].map((r) => ({ start: 2 + i * 7 + r * 75, end: 6 + i * 7 + r * 75, cue })))
            .sort((x, y) => x.start - y.start),
  };
}

export function songFacts() {
  // Made-up words for a few songs, to try lyrics search.
  const words = [
    "I walked the road alone tonight\nWith nothing but the stars in sight\nAnd I'm too far behind to call your name",
    "Paper boats on a silver tide\nCarry the words I never said\nOh, the river knows where we hide",
    "Se fue la luz de la mañana\nY no me queda nada\nCanto para ti, mi corazón",
  ];
  const out: Record<string, unknown> = {};
  library.forEach((t, i) => {
    out[t.path] = {
      tempo: 90 + ((i * 13) % 50),
      drums: i % 3 === 0 ? 0 : 2 + (i % 4),
      loudness: 0.15 + (i % 5) * 0.08,
      singing: i % 4 === 0 ? 0.05 : 0.5,
      bass: i % 7 === 6 ? null : 0.05 + (i % 6) * 0.06,
      swing: i % 7 === 6 ? null : 2 + (i % 5) * 2,
      ready: i % 2 === 0,
      lang: i < 3 ? ["en", "en", "es"][i] : null,
      words: i < 3 ? words[i] : null,
      translations: i === 0 ? ["tr"] : [],
      // One of each kind of words: an .lrc with a translation file,
      // plain tags, PalmSong's, and none.
      words_from: i < 3 ? (["file", "tags", "written"] as const)[i] : null,
      timed: i !== 1,
      lrc_translations: i === 0 ? ["tr"] : [],
    };
  });
  return out;
}

/** `saved`: what lyrics_save was last given. */
export function lyrics(saved: Pick<Lyrics, "lines" | "voices" | "singersSet"> | null) {
  const duet = params.get("duet");
  // Placeholder words, one line every 4 s, timed word by word.
  const lines = Array.from({ length: 58 }, (_, i) => {
    const start = 2 + i * 4;
    const text = `Line ${i + 1} of the words, sung right here`;
    const words = text.split(" ").map((w, k, all) => ({ start: start + (k * 3) / all.length, end: start + ((k + 1) * 3) / all.length, text: w }));
    // ?duet=1: two voices taking verses of four lines; ?duet=names: named.
    return { start, end: start + 3, text, words, ...(duet ? { voice: Math.floor(i / 4) % 2 } : {}) };
  });
  return {
    lines,
    // ?untimed=1: lyrics that found no times.
    timing: params.has("untimed") ? "none" : "words",
    source: "written",
    ...(saved ? { source: "file", lines: saved.lines, voices: saved.voices, singersSet: saved.singersSet } : {}),
    ...(!saved && duet === "names" ? { voices: ["Donna", "Sam"] } : {}),
    translation: { lang: "tr", lines: lines.map((_, k) => `Sözlerin ${k + 1}. satırı, tam burada söylendi`), edited: false },
  };
}
