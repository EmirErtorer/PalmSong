// Where a song's words come from, as a small badge: its .lrc file, its tags, or written by
// PalmSong.
import { langName, type Facts } from "../lib/facts";
import { tx, txn } from "../i18n";

type From = "file" | "tags" | "written";

const LABEL: Record<From, string> = { file: "LRC", tags: tx("Tags"), written: "PalmSong" };

/** One sentence on where the words come from and how they're timed. */
function lyricsSourceText(from: From, timed: boolean, translations: string[] = []): string {
  const where = from === "file" ? tx("From the .lrc file next to the song.") : from === "tags" ? tx("From the song's own tags.") : tx("Written by PalmSong from the singing.");
  const times = from !== "written" && !timed && tx("Not timed: PalmSong times them from the singing once the song is prepared.");
  const tr = translations.length > 0 && txn(translations.length, "Translation file: {languages}.", "Translation files: {languages}.", { languages: translations.map(langName).join(", ") });
  return [where, times, tr].filter(Boolean).join(" ");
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
