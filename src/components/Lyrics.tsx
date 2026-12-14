// The song's words on the Feel stage: the line being sung, lit word by word
// on the music clock, with the next line below it.
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { livePosition, toast, useStore } from "../lib/store";
import type { Lyrics as LyricsData } from "../lib/types";
import { useFrame } from "./Controls";

const HIDE_KEY = "palmsong.lyricsHidden";

/** Which line is on at `t`: the last one started, held until the next. */
function lineAt(l: LyricsData, t: number): number {
  let i = -1;
  for (let k = 0; k < l.lines.length; k++) {
    if (l.lines[k].start - 0.15 <= t) i = k;
    else break;
  }
  // A line stays up through the pause after it, but not for ever.
  if (i >= 0 && t > l.lines[i].end + 4 && (l.lines[i + 1]?.start ?? Infinity) - t > 1.5) return -1;
  return i;
}

export function Lyrics() {
  const id = useStore((s) => (s.player?.listening ? null : (s.player?.track?.id ?? null)));
  const path = useStore((s) => s.player?.track?.path ?? "");
  const ready = useStore((s) => !!s.prepared[path]);
  const written = useStore((s) => s.lyricsAt[path] ?? 0);
  const [editing, setEditing] = useState<string[] | null>(null);
  const [saved, setSaved] = useState(0);
  const [lyrics, setLyrics] = useState<LyricsData | null>(null);
  const [hidden, setHidden] = useState(() => localStorage.getItem(HIDE_KEY) === "1");
  const [at, setAt] = useState<{ line: number; word: number }>({ line: -1, word: -1 });

  // Again once the song map is ready: plain lyrics are lined up with it.
  useEffect(() => {
    setLyrics(null);
    setEditing(null);
    if (!id) return;
    let live = true;
    api
      .lyrics(id)
      .then((l) => live && setLyrics(l))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [id, ready, written, saved]);

  useFrame(() => {
    if (!lyrics || hidden || editing || lyrics.timing === "none") return;
    const t = livePosition();
    const line = lineAt(lyrics, t);
    const words = line >= 0 ? lyrics.lines[line].words : [];
    let word = -1;
    for (let k = 0; k < words.length && words[k].start <= t; k++) word = k;
    if (line !== at.line || word !== at.word) setAt({ line, word });
  });

  if (!lyrics) return null;
  const toggle = () => {
    localStorage.setItem(HIDE_KEY, hidden ? "0" : "1");
    setHidden(!hidden);
  };
  if (hidden) {
    return (
      <div className="lyrics hidden">
        <button className="lyrics-toggle" onClick={toggle} title="Show the song's words">
          Lyrics
        </button>
      </div>
    );
  }
  if (lyrics.timing === "none") {
    return (
      <div className="lyrics">
        <div className="lyrics-wait muted">The words will follow the singing once this song is ready for Song mode.</div>
        <button className="lyrics-toggle" onClick={toggle} title="Hide the words">
          Hide
        </button>
      </div>
    );
  }
  const save = async () => {
    if (!editing || !id) return;
    const lines = lyrics.lines.map((l, k) => ({ ...l, text: editing[k].trim() })).filter((l) => l.text);
    try {
      await api.lyricsSave(id, lines);
      toast("Saved the lyrics next to the song");
      setSaved(Date.now());
    } catch (e) {
      toast(String(e), "error");
    }
  };
  if (editing) {
    return (
      <div className="lyrics editing">
        <div
          className="lyrics-edit-list"
          ref={(el) => {
            // Open at the line being sung.
            if (el && !el.dataset.placed) {
              el.dataset.placed = "1";
              (el.children[Math.max(0, at.line)] as HTMLElement | undefined)?.scrollIntoView({ block: "center" });
            }
          }}
        >
          {lyrics.lines.map((l, k) => (
            <label key={k} className="lyrics-edit-row">
              <span className="faint tabular">
                {Math.floor(l.start / 60)}:{String(Math.floor(l.start % 60)).padStart(2, "0")}
              </span>
              <input value={editing[k]} onChange={(e) => setEditing(editing.map((x, j) => (j === k ? e.target.value : x)))} />
            </label>
          ))}
        </div>
        <div className="row lyrics-edit-foot">
          <span className="faint" style={{ marginRight: "auto", fontSize: 12 }}>
            Saved as an .lrc file next to the song. Empty a line to remove it.
          </span>
          <button className="btn small" onClick={() => setEditing(null)}>
            Cancel
          </button>
          <button className="btn small primary" onClick={save}>
            Save
          </button>
        </div>
      </div>
    );
  }
  const cur = at.line >= 0 ? lyrics.lines[at.line] : null;
  const next = lyrics.lines[at.line + 1] ?? null;
  return (
    <div className="lyrics">
      <div className="lyrics-now" key={at.line}>
        {cur
          ? cur.words.length
            ? cur.words.map((w, k) => (
                <span key={k} className={k < at.word ? "sung" : k === at.word ? "singing" : ""}>
                  {w.text}{" "}
                </span>
              ))
            : <span className="sung">{cur.text}</span>
          : <span className="lyrics-rest">·  ·  ·</span>}
      </div>
      <div className="lyrics-next">{next?.text ?? " "}</div>
      {lyrics.source === "written" && <span className="lyrics-by" title="PalmSong wrote these from the singing; some words may be wrong">Written by PalmSong</span>}
      <div className="lyrics-tools">
        <button className="lyrics-toggle" onClick={() => setEditing(lyrics.lines.map((l) => l.text))} title="Fix the words">
          Edit
        </button>
        <button className="lyrics-toggle" onClick={toggle} title={lyrics.timing === "aligned" ? "Timed from the singing. Hide the words" : "Hide the words"}>
          Hide
        </button>
      </div>
    </div>
  );
}
