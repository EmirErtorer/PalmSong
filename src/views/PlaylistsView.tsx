// Playlists: every list as a card (the ones PalmSong keeps for you, then
// yours), and one list open with its songs.
import { useMemo, useState } from "react";
import { useMusic, totalTime } from "../lib/music";
import { BUILT_IN, BUILT_IN_ABOUT, byHand, createPlaylist, draftSmart, dropDraft, importM3u, isBuiltIn, songsOf } from "../lib/playlists";
import { playAll, setState, useStore } from "../lib/store";
import type { Playlist, Track } from "../lib/types";
import { BackButton, RowButton } from "../components/Controls";
import { useFacts } from "../lib/facts";
import { ListReady, PrepareStrip } from "../components/Prepare";
import { IconList, IconPlay, IconPlus, IconSpark } from "../components/Icons";
import { PlaylistHead } from "../components/Playlists";
import { PlaylistArt } from "../components/PlaylistCover";
import { SmartEditor } from "../components/SmartEditor";
import { SongTable } from "../components/SongTable";
import { tx, txn, txc } from "../i18n";

/** Up to four different covers from a list's songs. */
function Card({ p, songs }: { p: Playlist; songs: Track[] }) {
  return (
    <div className="pl-card" role="button" tabIndex={0} onClick={() => setState({ playlistOpen: p.id })} onKeyDown={(e) => e.key === "Enter" && setState({ playlistOpen: p.id })}>
      <div className="pl-card-art">
        <PlaylistArt p={p} songs={songs} />
        {p.id !== "built:ready" && <ListReady songs={songs} />}
        {songs.some((t) => !t.error) && (
          <RowButton className="pl-card-play" title={tx("Play {name}", { name: p.name })} onClick={() => playAll(songs)}>
            <IconPlay />
          </RowButton>
        )}
      </div>
      <div dir="auto" className="pl-card-name ellipsis">
        {p.smart && !isBuiltIn(p) && <IconSpark />}
        {p.name}
      </div>
      <div className="faint ellipsis">
        {txn(songs.length, "{n} song", "{n} songs")}
        {songs.length > 0 && ` · ${totalTime(songs)}`}
      </div>
    </div>
  );
}

export function PlaylistsView() {
  useMusic();
  const library = useStore((s) => s.library);
  const prepared = useStore((s) => s.prepared);
  const lists = useStore((s) => s.playlists);
  const openId = useStore((s) => s.playlistOpen);
  const draft = useStore((s) => s.draft);
  const open = openId ? (BUILT_IN.find((p) => p.id === openId) ?? lists.find((p) => p.id === openId) ?? (draft?.id === openId ? draft : null)) : null;
  const making = !!open && open === draft;
  // Smart rules about the music read the song facts.
  const facts = useFacts();
  const songs = useMemo(() => (open ? songsOf(open, library, prepared) : []), [open, library, prepared, facts]);
  const added = useMemo(() => (open?.smart && open.entries.length ? { list: open, ids: byHand(open, library, prepared) } : null), [open, library, prepared, facts]);
  const [q, setQ] = useState("");

  if (open) {
    const own = !open.smart ? open : null;
    return (
      <div className="col" style={{ gap: 16 }}>
        <BackButton to={tx("Playlists")} onClick={() => (making ? dropDraft() : setState({ playlistOpen: null }))} />
        <PlaylistHead p={open} songs={songs} making={making} onGone={() => setState({ playlistOpen: null })} about={BUILT_IN_ABOUT[open.id]} />
        {open.smart && !isBuiltIn(open) && <SmartEditor key={open.id} p={open} />}
        <PrepareStrip />
        {songs.length > 8 && <input className="search" placeholder={tx("Search {name}", { name: open.name })} value={q} onChange={(e) => setQ(e.target.value)} />}
        <SongTable
          songs={songs}
          query={q}
          where={own ? "playlist" : "other"}
          list={own}
          added={added}
          emptyText={own ? tx("Nothing here yet. Use Add songs above, or right-click songs anywhere and pick Add to a playlist.") : open.smart?.rules.length && !isBuiltIn(open) ? tx("No song fits these rules. Change one or remove it.") : tx("Nothing here yet.")}
        />
      </div>
    );
  }

  return (
    <div className="col" style={{ gap: 18 }}>
      <div className="row" style={{ gap: 8, alignItems: "flex-end" }}>
        <div style={{ marginInlineEnd: "auto" }}>
          <h1>{tx("Playlists")}</h1>
          <div className="muted" style={{ marginTop: 4 }}>
            {lists.length ? txn(lists.length, "{n} of yours", "{n} of yours") : tx("Make your own, or one that fills automatically")}
          </div>
        </div>
        <button className="btn" onClick={async () => setState({ playlistOpen: (await importM3u()) ?? null })}>{tx("Import .m3u")}</button>
        <button className="btn" onClick={() => draftSmart()}>
          <IconSpark />{" "}{tx("Smart playlist")}</button>
        <button className="btn primary" onClick={() => setState({ playlistOpen: createPlaylist().id })}>
          <IconPlus />{" "}{tx("New playlist")}</button>
      </div>
      <section className="pl-group auto">
        <div className="pl-group-head">
          <h2>{txc("playlists", "Automatic")}</h2>
          <span className="faint">{tx("Updated automatically")}</span>
        </div>
        <div className="pl-grid">
          {BUILT_IN.map((p) => (
            <Card key={p.id} p={p} songs={songsOf(p, library, prepared)} />
          ))}
        </div>
      </section>
      <section className="pl-group">
        <div className="pl-group-head">
          <h2>{tx("Your playlists")}</h2>
          {lists.length > 0 && <span className="faint">{lists.length}</span>}
        </div>
        {lists.length ? (
          <div className="pl-grid">
            {lists.map((p) => (
              <Card key={p.id} p={p} songs={songsOf(p, library, prepared)} />
            ))}
          </div>
        ) : (
          <button className="pl-new-card" onClick={() => setState({ playlistOpen: createPlaylist().id })}>
            <IconList />
            <span>{tx("Make your first playlist")}</span>
          </button>
        )}
      </section>
    </div>
  );
}
