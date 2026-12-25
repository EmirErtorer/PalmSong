// Fixing the words of a song or of its translation, line by line.
import { useState } from "react";
import { api, fmtTime } from "../../lib/api";
import { toast } from "../../lib/store";
import { EditFoot, type EditorProps } from "./Editing";
import { fromRust, tx } from "../../i18n";

/** `translation`: edits that instead of the words. `startAt`: the line to
 *  open at. */
export function WordsEdit(props: Omit<EditorProps, "path" | "delay"> & { translation: boolean; startAt: number }) {
  const { id, lyrics, translation, startAt, onDone, children } = props;
  const tr = translation ? lyrics.translation : null;
  const [texts, setTexts] = useState(() => (tr ? [...tr.lines] : lyrics.lines.map((l) => l.text)));
  const save = async () => {
    try {
      if (tr) {
        await api.translationSave(id, tr.lang, texts);
        toast(tx("Saved the translation next to the song"));
      } else {
        const lines = lyrics.lines.map((l, k) => ({ ...l, text: texts[k].trim() })).filter((l) => l.text);
        await api.lyricsSave(id, lines, lyrics.voices ?? [], !!lyrics.singersSet);
        toast(tx("Saved the lyrics next to the song"));
      }
      onDone(true);
    } catch (e) {
      toast(fromRust(e), "error");
    }
  };
  return (
    <>
      <div
        className="lyrics-edit-list"
        ref={(el) => {
          if (!el || el.dataset.placed) return;
          el.dataset.placed = "1";
          el.children[Math.max(0, startAt)]?.scrollIntoView({ block: "center" });
        }}
      >
        {lyrics.lines.map((l, k) => (
          <label key={k} className="lyrics-edit-row">
            <span className="faint tabular">{fmtTime(l.start)}</span>
            <span className="lyrics-edit-field">
              <input value={texts[k]} onChange={(e) => setTexts(texts.map((x, j) => (j === k ? e.target.value : x)))} />
              {tr && <span className="lyrics-edit-orig faint">{l.text}</span>}
            </span>
          </label>
        ))}
      </div>
      <EditFoot
        hint={tr ? tx("Kept next to the song.") : tx("Empty a line to remove it.")}
        saveTitle={tx("Saved as an .lrc file next to the song")}
        onCancel={() => onDone(false)}
        onSave={save}
      >
        {children}
      </EditFoot>
    </>
  );
}
