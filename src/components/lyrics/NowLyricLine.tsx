import { useRef, useState, type ReactNode } from "react";
import { api } from "../../lib/api";
import { delayOf, lineAt, originalLeads } from "../../lib/lyrics";
import { livePosition, useStore } from "../../lib/store";
import type { Lyrics } from "../../lib/types";
import { useLoad } from "../../lib/useLoad";
import { useFrame } from "../../lib/frames";

/** The line being sung, small, for the player bar. Not on Feel or Lyrics, which show the words
 *  already; `always` for the menu-bar panel, which has no pages. */
export function NowLyricLine({ fallback, always = false }: { fallback: ReactNode; always?: boolean }) {
  const id = useStore((s) => (s.player?.listening ? null : (s.player?.track?.id ?? null)));
  const path = useStore((s) => s.player?.track?.path ?? "");
  const ready = useStore((s) => !!s.prepared[path]);
  const written = useStore((s) => s.lyricsAt[path] ?? 0);
  const shown = useStore((s) => always || (s.view !== "feel" && s.view !== "lyrics"));
  const [lyrics, setLyrics] = useState<Lyrics | null>(null);
  const [line, setLine] = useState(-1);
  const delay = useRef(0);
  useLoad(
    () => {
      setLyrics(null);
      setLine(-1);
      return id && shown ? api.lyrics(id) : null;
    },
    (l) => {
      delay.current = delayOf(path);
      setLyrics(l && l.timing !== "none" && l.lines.length ? l : null);
    },
    [id, ready, written, shown],
  );
  useFrame(() => {
    if (!lyrics) return;
    const k = lineAt(lyrics, livePosition() - delay.current);
    if (k !== line) setLine(k);
  });
  if (!lyrics || line < 0) return <>{fallback}</>;
  const text = (!originalLeads() && lyrics.translation?.lines[line]) || lyrics.lines[line].text;
  return (
    <span key={line} className="np-lyric" title={text}>
      {text}
    </span>
  );
}
