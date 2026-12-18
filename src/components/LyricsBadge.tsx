// Where a song's words come from, as a small badge: the .lrc file beside
// it, its tags, or written by PalmSong. Shared by the library and the
// Lyrics page so both say the same thing.
import { langName, type Facts } from "../lib/facts";
import type { Lyrics } from "../lib/types";

type From = "file" | "tags" | "written";

const LABEL: Record<From, string> = { file: "LRC", tags: "Tags", written: "PalmSong" };

/** One sentence on where the words come from and how they're timed. */
export function lyricsSourceText(from: From, timed: boolean, translations: string[] = []): string {
  const where =
    from === "file" ? "From the .lrc file next to the song" : from === "tags" ? "From the song's own tags" : "Written by PalmSong from the singing";
  const times = from === "written" || timed ? "" : ", not timed: PalmSong times them from the singing once the song is prepared";
  const tr = translations.length ? `. Translation file${translations.length > 1 ? "s" : ""}: ${translations.map(langName).join(", ")}` : "";
  return `${where}${times}${tr}.`;
}

/** The badge for a song's facts; nothing when it has no words. */
export function LyricsBadge({ facts }: { facts: Facts | undefined }) {
  const from = facts?.words_from;
  if (!from) return null;
  const tr = facts.lrc_translations ?? [];
  return (
    <span className={`badge lyrics-badge ${facts.timed || from === "written" ? "" : "plain"}`} title={lyricsSourceText(from, facts.timed, tr)}>
      {LABEL[from]}
      {tr.length > 0 && <i>+{tr.length === 1 ? tr[0].toUpperCase() : tr.length}</i>}
    </span>
  );
}

/** The same, for lyrics already loaded (the Lyrics page). */
export function lyricsBadgeOf(l: Lyrics): { label: string; title: string } {
  return { label: LABEL[l.source], title: lyricsSourceText(l.source, l.timing === "words" || l.timing === "lines") };
}
