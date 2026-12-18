// Playlists: every list as a card (the ones PalmSong keeps for you, then
// yours), and one list open with its songs.
import { useMemo, useState } from "react";
import { useMusic, totalTime } from "../lib/music";
import { BUILT_IN, BUILT_IN_ABOUT, createPlaylist, createSmart, importM3u, isBuiltIn, songsOf } from "../lib/playlists";
import { playAll, setState, useStore } from "../lib/store";
import type { Playlist, Track } from "../lib/types";
import { BackButton, Cover } from "../components/Controls";
import { useFacts } from "../lib/facts";
import { ListReady, PrepareStrip } from "../components/Prepare";
import { IconList, IconPlay, IconPlus, IconSpark } from "../components/Icons";
import { PlaylistHead } from "../components/Playlists";
import { SongTable } from "../components/SongTable";

/** Up to four different covers from a list's songs. */
export function Mosaic({ songs, size = 168 }: { songs: Track[]; size?: number }) {
  const covers: string[] = [];
  for (const t of songs) {
    if (t.cover && !covers.includes(t.cover)) covers.push(t.cover);
    if (covers.length === 4) break;
  }
  if (covers.length < 4) return <Cover path={covers[0]} size={size} radius={10} />;
  return (
    <div className="mosaic" style={{ width: size, height: size }}>
      {covers.map((c) => (
        <Cover key={c} path={c} />
      ))}
    </div>
  );
}

function Card({ p, songs }: { p: Playlist; songs: Track[] }) {
  return (
    <div className="pl-card" role="button" tabIndex={0} onClick={() => setState({ playlistOpen: p.id })} onKeyDown={(e) => e.key === "Enter" && setState({ playlistOpen: p.id })}>
      <div className="pl-card-art">
        <Mosaic songs={songs} />
        {p.id !== "built:ready" && <ListReady songs={songs} />}
        {songs.some((t) => !t.error) && (
          <button
            className="pl-card-play"
            title={`Play ${p.name}`}
            onClick={(e) => {
              e.stopPropagation();
              playAll(songs);
            }}
          >
            <IconPlay />
          </button>
        )}
      </div>
      <div className="pl-card-name ellipsis">
        {p.smart && !isBuiltIn(p) && <IconSpark />}
        {p.name}
      </div>
      <div className="faint ellipsis">
        {songs.length} {songs.length === 1 ? "song" : "songs"}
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
  const open = openId ? (BUILT_IN.find((p) => p.id === openId) ?? lists.find((p) => p.id === openId) ?? null) : null;
  // Smart rules about the music read the song facts.
  const facts = useFacts();
  const songs = useMemo(() => (open ? songsOf(open, library, prepared) : []), [open, library, prepared, facts]); // eslint-disable-line react-hooks/exhaustive-deps
  const [q, setQ] = useState("");

  if (open) {
    const own = !open.smart ? open : null;
    return (
      <div className="col" style={{ gap: 16 }}>
        <BackButton to="Playlists" onClick={() => setState({ playlistOpen: null })} />
        <PlaylistHead p={open} songs={songs} onGone={() => setState({ playlistOpen: null })} about={BUILT_IN_ABOUT[open.id]} />
        <PrepareStrip />
        {songs.length > 8 && <input className="search" placeholder={`Search ${open.name}`} value={q} onChange={(e) => setQ(e.target.value)} />}
        <SongTable
          songs={songs}
          query={q}
          where={own ? "playlist" : "other"}
          list={own}
          emptyText={own ? "Nothing here yet. Use Add songs above, or right-click songs anywhere and pick Add to a playlist." : "Nothing here yet."}
        />
      </div>
    );
  }

  return (
    <div className="col" style={{ gap: 18 }}>
      <div className="row" style={{ gap: 8, alignItems: "flex-end" }}>
        <div style={{ marginRight: "auto" }}>
          <h1>Playlists</h1>
          <div className="muted" style={{ marginTop: 4 }}>
            {lists.length ? `${lists.length} of yours` : "Make your own, or let a smart one fill itself"}
          </div>
        </div>
        <button className="btn" onClick={async () => setState({ playlistOpen: (await importM3u()) ?? null })}>
          Import .m3u
        </button>
        <button className="btn" onClick={() => setState({ playlistOpen: createSmart().id })}>
          <IconSpark /> Smart playlist
        </button>
        <button className="btn primary" onClick={() => setState({ playlistOpen: createPlaylist().id })}>
          <IconPlus /> New playlist
        </button>
      </div>
      <section className="pl-group auto">
        <div className="pl-group-head">
          <h2>Automatic</h2>
          <span className="faint">Filled from your favourites, what you play and what you add</span>
        </div>
        <div className="pl-grid">
          {BUILT_IN.map((p) => (
            <Card key={p.id} p={p} songs={songsOf(p, library, prepared)} />
          ))}
        </div>
      </section>
      <section className="pl-group">
        <div className="pl-group-head">
          <h2>Your playlists</h2>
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
            <span>Make your first playlist</span>
          </button>
        )}
      </section>
    </div>
  );
}
