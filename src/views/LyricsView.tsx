// The Lyrics page: the song's words, full size, with everything about
// writing, timing and translating them.
import { Lyrics } from "../components/lyrics/Lyrics";

export function LyricsView() {
  return (
    <div className="lyrics-view">
      <h1>Lyrics</h1>
      <div className="muted lyrics-view-sub">Follow along with lyrics and translations, all on this computer.</div>
      <Lyrics page />
    </div>
  );
}
