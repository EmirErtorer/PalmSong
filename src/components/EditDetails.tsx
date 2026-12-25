// Changing what a song, an album or a few songs are called. The changes are
// kept in PalmSong's library; the music files are never written to.
import { Fragment, useState } from "react";
import { api } from "../lib/api";
import { albumKey, albumsOf } from "../lib/music";
import { getState, setState, toast, useStore } from "../lib/store";
import type { Details, Track } from "../lib/types";
import { Cover } from "./Controls";
import { GenreField, type GenreEdit } from "./GenreField";
import { pickPicture } from "./PlaylistCover";
import { Sheet } from "./Sheet";
import { fromRust, tx, txn } from "../i18n";

type Field = Exclude<keyof Details, "genre_add" | "genre_remove">;
const FIELDS: { key: Field; label: string; number?: boolean; one?: boolean }[] = [
  { key: "title", label: tx("Title"), one: true },
  { key: "artist", label: tx("Artist") },
  { key: "album", label: tx("Album") },
  { key: "album_artist", label: tx("Album artist") },
  { key: "year", label: tx("Year"), number: true },
  { key: "track_number", label: tx("Track"), number: true, one: true },
  { key: "disc_number", label: tx("Disc"), number: true },
];

/** Change the details of these songs. */
export const editDetails = (songs: Track[]) => setState({ editing: songs.map((t) => t.id) });

/** Mounted once, in the app. */
export function EditDetailsHost() {
  const ids = useStore((s) => s.editing);
  const library = useStore((s) => s.library);
  if (!ids) return null;
  const want = new Set(ids);
  const songs = library.filter((t) => want.has(t.id));
  return songs.length ? <EditDetails key={ids.join()} songs={songs} /> : null;
}

function EditDetails({ songs }: { songs: Track[] }) {
  const one = songs.length === 1;
  const suggestions = useStore((s) => s.library);
  /** What they all have, or null when they differ. */
  const common = (k: Field) => {
    const v = String(songs[0][k] ?? "");
    return songs.every((t) => String(t[k] ?? "") === v) ? v : null;
  };
  const [was] = useState(() => Object.fromEntries(FIELDS.map((f) => [f.key, common(f.key)])) as Record<Field, string | null>);
  const [now, setNow] = useState<Partial<Record<Field, string>>>({});
  const [genres, setGenres] = useState<GenreEdit>({ add: [], remove: [] });
  // A genre still being typed: Save puts it in as well.
  const [typing, setTyping] = useState("");
  const [cover, setCover] = useState<{ file: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const fields = FIELDS.filter((f) => one || !f.one);
  const changed = fields.filter((f) => now[f.key] != null && now[f.key]!.trim() !== (was[f.key] ?? "\0"));
  const noTitle = now.title != null && !now.title.trim();
  const covers = new Set(songs.map((t) => t.cover));
  const close = () => setState({ editing: null });

  const run = async (work: () => Promise<void>, said: string) => {
    setBusy(true);
    // An album page follows its songs to the album's new name.
    const at = getState().libraryAt;
    const follow = at.tab === "album" && songs.some((t) => albumKey(t) === at.key) ? songs[0].id : null;
    try {
      const before = getState().library;
      await work();
      // The changed library comes by itself, a moment sooner or later.
      for (let i = 0; i < 20 && getState().library === before; i++) await new Promise((r) => setTimeout(r, 50));
      const t = follow && getState().library.find((x) => x.id === follow);
      if (t) setState({ libraryAt: t.album ? { tab: "album", key: albumKey(t) } : { tab: "albums" } });
      toast(said);
      close();
    } catch (e) {
      toast(fromRust(e), "error");
      setBusy(false);
    }
  };
  const save = () =>
    run(
      () =>
        api.detailsEdit(
          songs.map((t) => t.id),
          {
            ...Object.fromEntries(changed.map((f) => [f.key, f.number ? Number(now[f.key]!.trim()) || 0 : now[f.key]!.trim()])),
            genre_add: typing ? [...genres.add, typing] : genres.add,
            genre_remove: genres.remove,
          } as Details,
          cover,
        ),
      one ? tx("Changed {title}", { title: songs[0].title }) : txn(songs.length, "Changed {n} song", "Changed {n} songs"),
    );
  const reset = () => run(() => api.detailsReset(songs.map((t) => t.id)), tx("Back to the details in the files"));

  const ready = (changed.length > 0 || genres.add.length > 0 || genres.remove.length > 0 || !!typing || !!cover) && !noTitle && !busy;
  const list = (k: Field) => (k === "artist" || k === "album" || k === "album_artist" ? k : null);
  const names = (k: "artist" | "album" | "album_artist") => [...new Set(suggestions.map((t) => t[k]).filter((x): x is string => !!x))].sort((a, b) => a.localeCompare(b));
  return (
    <Sheet title={one ? songs[0].title : was.album ? txn(songs.length, "{album}: {n} song", "{album}: {n} songs", { album: was.album }) : txn(songs.length, "{n} song", "{n} songs")} className="edit-details" onClose={close}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) save();
        }}
      >
        <div className="edit-body">
          <div className="edit-cover">
            {!cover && covers.size > 1 ? <div className="edit-covers-differ muted">{tx("Several covers")}</div> : <Cover path={songs[0].cover} size={168} />}
            <button type="button" className="btn small" onClick={async () => setCover((await pickPicture()) ?? cover)}>
              {cover ? tx("Another picture…") : tx("Choose a picture…")}
            </button>
            {cover && <span dir="auto" className="faint ellipsis">{cover.file.split(/[\\/]/).pop()}</span>}
          </div>
          <div className="edit-fields" style={{ gridTemplateColumns: `repeat(${fields.filter((f) => f.number).length}, minmax(0, 1fr))` }}>
            {fields.map((f) => (
              <Fragment key={f.key}>
                {f.key === "year" && <GenreField songs={songs} library={suggestions} edit={genres} onChange={setGenres} onTyping={setTyping} />}
                <label className={f.number ? "short" : ""}>
                  <span>{f.label}</span>
                  <input
                    className="search"
                    value={now[f.key] ?? was[f.key] ?? ""}
                    placeholder={was[f.key] == null ? tx("Different in each") : ""}
                    inputMode={f.number ? "numeric" : undefined}
                    list={list(f.key) ? `edit-${f.key}` : undefined}
                    autoFocus={f === fields[0]}
                    onChange={(e) => setNow({ ...now, [f.key]: f.number ? e.target.value.replace(/\D/g, "").slice(0, 4) : e.target.value })}
                  />
                  {list(f.key) && (
                    <datalist id={`edit-${f.key}`}>
                      {names(list(f.key)!).map((n) => (
                        <option key={n} value={n} />
                      ))}
                    </datalist>
                  )}
                </label>
              </Fragment>
            ))}
          </div>
        </div>
        <div className="row" style={{ gap: 8, justifyContent: "flex-end" }}>
          <span className="muted" style={{ marginInlineEnd: "auto", fontSize: 12.5 }}>
            {noTitle ? tx("A song needs a title.") : tx("Kept in PalmSong. Your music files stay as they are.")}
          </span>
          {songs.some((t) => t.edited) && (
            <button type="button" className="btn" disabled={busy} onClick={reset} title={tx("Forget the changes made here")}>{tx("Use the file's own")}</button>
          )}
          <button type="button" className="btn" onClick={close}>{tx("Cancel")}</button>
          <button className="btn primary" disabled={!ready}>{tx("Save")}</button>
        </div>
      </form>
    </Sheet>
  );
}

/** A picture dropped on an album becomes its cover. */
export async function dropCover(key: string, file: string) {
  const a = albumsOf(getState().library).find((x) => x.key === key);
  if (!a) return;
  try {
    await api.detailsEdit(a.songs.map((t) => t.id), {}, { file });
    toast(tx("Changed the cover of {title}", { title: a.title }));
  } catch (e) {
    toast(fromRust(e), "error");
  }
}
