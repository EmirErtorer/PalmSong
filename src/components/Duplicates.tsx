// The songs that are in the library more than once: keep the best copy of
// each and take the others out, in one go.
import { useMemo, useState } from "react";
import { api, formatBadge } from "../lib/api";
import { copiesIn, type Copies } from "../lib/duplicates";
import { mergeSongs } from "../lib/music";
import { setState, toast, useStore } from "../lib/store";
import { Cover } from "./Controls";
import { IconCheck } from "./Icons";
import { Sheet } from "./Sheet";

/** Groups drawn at once; more come at the end of the list. */
const PAGE = 60;

/** Mounted once, in the app. */
export function DuplicatesHost() {
  const open = useStore((s) => s.duplicatesOpen);
  return open ? <Duplicates /> : null;
}

/** "Liked Songs/12 - Song.flac": enough of the path to tell copies apart. */
const shortPath = (p: string) => p.split(/[\\/]/).slice(-2).join(" / ");

function Duplicates() {
  const library = useStore((s) => s.library);
  const prepared = useStore((s) => s.prepared);
  const groups = useMemo(() => copiesIn(library, prepared), [library, prepared]);
  // What was clicked, on top of what's suggested.
  const [flipped, setFlipped] = useState<Set<string>>(new Set());
  const [shown, setShown] = useState(PAGE);
  const goes = (g: Copies, id: string) => g.extra.includes(id) !== flipped.has(id);
  const pairs = groups.flatMap((g) => {
    const keep = g.songs.find((t) => !goes(g, t.id));
    return keep ? g.songs.filter((t) => goes(g, t.id)).map((t): [string, string] => [t.id, keep.id]) : [];
  });
  const close = () => setState({ duplicatesOpen: false });
  const flip = (g: Copies, id: string) => {
    if (!goes(g, id) && g.songs.filter((t) => !goes(g, t.id)).length === 1) return toast("One copy has to stay. Keep another one first.");
    const f = new Set(flipped);
    if (!f.delete(id)) f.add(id);
    setFlipped(f);
  };
  const remove = async () => {
    try {
      await api.libraryMerge(pairs);
      mergeSongs(pairs);
      toast(`Took ${pairs.length} extra ${pairs.length === 1 ? "copy" : "copies"} out of the library`);
      close();
    } catch (e) {
      toast(String(e), "error");
    }
  };
  return (
    <Sheet title="Songs you have more than once" className="dupes" onClose={close}>
      {groups.length === 0 ? (
        <div className="muted" style={{ padding: "30px 0", textAlign: "center" }}>
          Every song is in your library once.
        </div>
      ) : (
        <>
          <p className="muted">
            The best copy of each is kept: the one that sounds best, then the one that's prepared. Copies on another album stay unless you pick them.
          </p>
          <div
            className="dupes-list"
            onScroll={(e) => {
              const el = e.currentTarget;
              if (shown < groups.length && el.scrollTop + el.clientHeight > el.scrollHeight - 400) setShown(shown + PAGE);
            }}
          >
            {groups.slice(0, shown).map((g) => (
              <div key={g.key} className="dupe">
                <Cover path={g.songs[0].cover} size={44} radius={6} />
                <div style={{ minWidth: 0 }}>
                  <div className="ellipsis">
                    <b>{g.songs[0].title}</b> <span className="muted">{g.songs[0].artist}</span>
                  </div>
                  {g.songs.map((t) => {
                    const out = goes(g, t.id);
                    return (
                      <button key={t.id} className={`dupe-copy ${out ? "out" : ""}`} aria-pressed={!out} onClick={() => flip(g, t.id)} title={t.path}>
                        <span className={`add-tick ${out ? "" : "on"}`}>{!out && <IconCheck />}</span>
                        <span className="badge">{formatBadge(t)}</span>
                        <span className="ellipsis">
                          {t.album ?? "No album"} <span className="faint">{shortPath(t.path)}</span>
                        </span>
                        <span className="dupe-what">{out ? "Goes" : "Stays"}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
          <div className="row" style={{ gap: 8 }}>
            <span className="muted" style={{ marginRight: "auto", fontSize: 12.5 }}>
              The files stay on your disk. Playlists and favourites use the copy that stays.
            </span>
            <button className="btn" onClick={close}>
              Cancel
            </button>
            <button className="btn primary" disabled={!pairs.length} onClick={remove}>
              Take out {pairs.length} {pairs.length === 1 ? "copy" : "copies"}
            </button>
          </div>
        </>
      )}
    </Sheet>
  );
}
