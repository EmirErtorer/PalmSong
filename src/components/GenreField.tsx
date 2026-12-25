// The genres of the songs being edited, each as a small tag to take out, with a
// field to add more. Songs with different genres keep what isn't touched here.
import { useMemo, useState } from "react";
import { genresOf } from "../lib/music";
import type { Track } from "../lib/types";
import { IconPlus, IconX } from "./Icons";
import { tx } from "../i18n";

/** Genres to add to every song, and to take out of them. */
export interface GenreEdit {
  add: string[];
  remove: string[];
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
const within = (list: string[], g: string) => list.some((x) => same(x, g));

export function GenreField({ songs, library, edit, onChange, onTyping }: { songs: Track[]; library: Track[]; edit: GenreEdit; onChange: (e: GenreEdit) => void; onTyping: (text: string) => void }) {
  const [text, setTyped] = useState("");
  const setText = (v: string) => {
    setTyped(v);
    onTyping(v.trim());
  };
  // Each genre with how many of the songs have it, before any change here.
  const [had] = useState(() => {
    const out = new Map<string, { name: string; n: number }>();
    for (const t of songs)
      for (const g of genresOf(t)) {
        const k = g.toLowerCase();
        out.set(k, { name: out.get(k)?.name ?? g, n: (out.get(k)?.n ?? 0) + 1 });
      }
    return [...out.values()];
  });
  const known = useMemo(() => {
    const names = new Map<string, string>();
    for (const g of library.flatMap(genresOf)) if (!names.has(g.toLowerCase())) names.set(g.toLowerCase(), g);
    return [...names.values()].sort((a, b) => a.localeCompare(b));
  }, [library]);

  const shown = [
    ...had.filter((h) => !within(edit.remove, h.name)).map((h) => ({ name: h.name, some: h.n < songs.length && !within(edit.add, h.name) ? h.n : 0 })),
    ...edit.add.filter((g) => !had.some((h) => same(h.name, g))).map((name) => ({ name, some: 0 })),
  ];

  const add = (of: string) => {
    let { add, remove } = edit;
    for (const typed of genresOf({ genre: of })) {
      // Written the way the library has it already.
      const g = known.find((k) => same(k, typed)) ?? typed;
      const was = had.find((h) => same(h.name, g));
      remove = remove.filter((x) => !same(x, g));
      if (!within(add, g) && (was?.n ?? 0) < songs.length) add = [...add, g];
    }
    onChange({ add, remove });
  };
  const drop = (g: string) =>
    onChange({
      add: edit.add.filter((x) => !same(x, g)),
      remove: had.some((h) => same(h.name, g)) ? [...edit.remove, g] : edit.remove,
    });
  const commit = () => {
    if (text.trim()) add(text);
    setText("");
  };

  return (
    <div className="edit-field">
      <label htmlFor="edit-genre">{tx("Genres")}</label>
      <div className="genre-box">
        {shown.map(({ name, some }) => (
          <span key={name.toLowerCase()} className={`genre-tag ${some ? "some" : ""}`}>
            {some ? (
              <button type="button" className="genre-all" title={tx("Add to all")} onClick={() => add(name)}>
                <IconPlus />
                <span dir="auto" className="ellipsis">{name}</span>
                <span className="faint tabular">{tx("{n} of {all}", { n: some, all: songs.length })}</span>
              </button>
            ) : (
              <span dir="auto" className="ellipsis">{name}</span>
            )}
            <button type="button" aria-label={tx("Remove {name}", { name })} title={tx("Remove {name}", { name })} onClick={() => drop(name)}>
              <IconX />
            </button>
          </span>
        ))}
        <input
          id="edit-genre"
          list="edit-genres"
          value={text}
          placeholder={tx("Add a genre")}
          onChange={(e) => {
            const v = e.target.value;
            const how = (e.nativeEvent as InputEvent).inputType;
            // A comma ends one, and so does picking one from the list.
            if (/[,;]/.test(v) || ((!how || how === "insertReplacementText") && known.includes(v))) {
              add(v);
              setText("");
            } else setText(v);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && text.trim()) {
              e.preventDefault();
              commit();
            } else if (e.key === "Backspace" && !text && songs.length === 1 && shown.length) drop(shown[shown.length - 1].name);
          }}
          onBlur={commit}
        />
        <datalist id="edit-genres">
          {known
            .filter((g) => !shown.some((s) => !s.some && same(s.name, g)))
            .map((g) => (
              <option key={g} value={g} />
            ))}
        </datalist>
      </div>
    </div>
  );
}
