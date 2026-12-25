// Under a song found by its words: the line it was found in, the typed
// words lit. Nothing when the song was found by its title, artist or album.
import { lyricHit, textMatches } from "../lib/search";
import type { Track } from "../lib/types";

export function LyricHit({ t, q }: { t: Track; q: string }) {
  if (textMatches(`${t.title} ${t.artist ?? ""} ${t.album ?? ""} ${t.album_artist ?? ""}`, q)) return null;
  const h = lyricHit(t, q);
  if (!h) return null;
  return (
    <div dir="auto" className="lyric-hit ellipsis" title={`${h.before}${h.hit}${h.after}`}>
      <span className="lyric-hit-mark" aria-hidden>
        ♪
      </span>
      {h.before}
      <mark>{h.hit}</mark>
      {h.after}
    </div>
  );
}
