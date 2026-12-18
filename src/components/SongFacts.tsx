// What PalmSong found in the song playing, in the side column: tap a number
// to read what it means, under the numbers.
import { useRef, useState, type ReactNode, type RefObject } from "react";
import { feltMode } from "../lib/listen";
import { meters, useStore } from "../lib/store";
import { noteName } from "../views/SongControls";
import { HideButton, useHidden } from "./Controls";
import { useFrame } from "../lib/frames";

type Fact = { id: string; value: ReactNode; label: string; about: string; live?: RefObject<HTMLElement | null> };

export function SongFacts() {
  const player = useStore((s) => s.player);
  const songMode = useStore((s) => feltMode(s) === "song");
  const [open, setOpen] = useState<string | null>(null);
  const [hidden, toggle] = useHidden("palmsong.factsHidden");
  const gain = useRef<HTMLElement>(null);
  useFrame(() => {
    if (gain.current) {
      const v = meters.smooth.auto_gain_db;
      gain.current.textContent = `${v >= 0 ? "+" : ""}${v.toFixed(1)} dB`;
    }
  });
  const live = !!player?.listening;
  if (!player?.track && !live) return null;
  if (hidden) {
    return (
      <div className="facts-hidden">
        <HideButton hidden onToggle={toggle} name="Song facts" title="Show the tempo, voice and drums of the song" />
      </div>
    );
  }
  const a = live ? null : player?.analysis;
  const song = songMode && !live ? player?.song : null;
  const facts: Fact[] = [];
  if (!live) {
    facts.push({
      id: "bpm",
      value: a ? Math.round(a.tempo) : player?.analyzing ? "…" : "–",
      label: "BPM",
      about: "Beats per minute: how fast the song's beat is. Beat and Hybrid pulse on it.",
    });
  }
  facts.push({
    id: "gain",
    value: <b ref={gain}>0.0 dB</b>,
    label: "Auto gain",
    about: "How much PalmSong turns the feel up or down right now, so quiet and loud songs feel about as strong.",
    live: gain,
  });
  if (song) {
    facts.push(
      {
        id: "voice",
        value: `${Math.round(song.voiced * 100)}%`,
        label: "With singing",
        about: "How much of the song has a voice in it. The melody you feel is there only while someone sings.",
      },
      {
        id: "range",
        value: song.notes > 0 ? `${noteName(song.low)}–${noteName(song.high)}` : "–",
        label: "Voice range",
        about: "The lowest to the highest note sung. The melody's feel follows the notes within this range.",
      },
      {
        id: "drums",
        value: song.drum_hits.toLocaleString(),
        label: "Drum hits",
        about: "Drum hits found in the song. You feel each one, in both hands.",
      },
    );
  } else if (a && !songMode) {
    facts.push({
      id: "kicks",
      value: a.kicks.toLocaleString(),
      label: "Kicks found",
      about: "Kick drum hits found in the song. Each one is a punch in your hands.",
    });
  }
  const shown = facts.find((f) => f.id === open);
  return (
    <div className="card song-status">
      <div className="card-head">
        <h3>{song ? "Ready" : live ? "Listening" : "This song"}</h3>
        {song && <span className="badge">{song.cached ? "Prepared earlier" : `Prepared in ${Math.round(song.build_secs)} s`}</span>}
        <HideButton hidden={false} onToggle={toggle} name="Song facts" title="Hide the song's facts" />
      </div>
      <div className="song-facts">
        {facts.map((f) => (
          <button key={f.id} className={`fact ${open === f.id ? "on" : ""}`} onClick={() => setOpen(open === f.id ? null : f.id)} title="What's this?">
            {f.live ? f.value : <b>{f.value}</b>}
            <span>{f.label}</span>
          </button>
        ))}
      </div>
      {shown ? <div className="fact-about">{shown.about}</div> : <div className="fact-hint faint">Tap a number to see what it means.</div>}
    </div>
  );
}
