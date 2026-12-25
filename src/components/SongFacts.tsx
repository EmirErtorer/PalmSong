// What PalmSong found in the song playing, in the side column: tap a number
// to read what it means, under the numbers.
import { useRef, useState, type ReactNode, type RefObject } from "react";
import { feltMode } from "../lib/listen";
import { meters, useStore } from "../lib/store";
import { noteName } from "../views/SongControls";
import { FoldCard } from "./FoldCard";
import { useFrame } from "../lib/frames";
import { num, percent, range, tx } from "../i18n";

type Fact = { id: string; value: ReactNode; label: string; about: string; live?: RefObject<HTMLElement | null> };

export function SongFacts() {
  const player = useStore((s) => s.player);
  const songMode = useStore((s) => feltMode(s) === "song");
  const [open, setOpen] = useState<string | null>(null);
  const gain = useRef<HTMLElement>(null);
  useFrame(() => {
    if (gain.current) {
      const v = meters.smooth.auto_gain_db;
      gain.current.textContent = `${v >= 0 ? "+" : ""}${num(v, 1)} dB`;
    }
  });
  const live = !!player?.listening;
  if (!player?.track && !live) return null;
  const a = live ? null : player?.analysis;
  const song = songMode && !live ? player?.song : null;
  const facts: Fact[] = [];
  if (!live) {
    facts.push({
      id: "bpm",
      value: a ? Math.round(a.tempo) : player?.analyzing ? "…" : "–",
      label: "BPM",
      about: tx("Beats per minute: how fast the song's beat is. Beat and Hybrid pulse on it."),
    });
  }
  facts.push({
    id: "gain",
    value: <b ref={gain}>{`${num(0, 1)} dB`}</b>,
    label: tx("Auto gain"),
    about: tx("Strength adjustment so all songs feel similar."),
    live: gain,
  });
  if (song) {
    facts.push(
      {
        id: "voice",
        value: percent(song.voiced),
        label: tx("With singing"),
        about: tx("How much of the song has singing."),
      },
      {
        id: "range",
        value: song.notes > 0 ? range(noteName(song.low), noteName(song.high)) : "–",
        label: tx("Voice range"),
        about: tx("Lowest to highest note sung."),
      },
      {
        id: "drums",
        value: num(song.drum_hits),
        label: tx("Drum hits"),
        about: tx("Drum hits found in the song. You feel each one, in both hands."),
      },
    );
  } else if (a && !songMode) {
    facts.push({
      id: "kicks",
      value: num(a.kicks),
      label: tx("Kicks found"),
      about: tx("Kick drum hits found in the song."),
    });
  }
  const shown = facts.find((f) => f.id === open);
  return (
    <FoldCard
      id="facts"
      title={song ? tx("Ready") : live ? tx("Listening") : tx("This song")}
      summary={a && `${Math.round(a.tempo)} BPM`}
      badge={song && <span className="badge">{song.cached ? tx("Prepared earlier") : tx("Prepared in {n} s", { n: Math.round(song.build_secs) })}</span>}
    >
      <div className="song-facts">
        {facts.map((f) => (
          <button key={f.id} className={`fact ${open === f.id ? "on" : ""}`} onClick={() => setOpen(open === f.id ? null : f.id)} title={tx("What's this?")}>
            {f.live ? f.value : <b>{f.value}</b>}
            <span>{f.label}</span>
          </button>
        ))}
      </div>
      {shown ? <div className="fact-about">{shown.about}</div> : <div className="fact-hint faint">{tx("Tap a number to see what it means.")}</div>}
    </FoldCard>
  );
}
