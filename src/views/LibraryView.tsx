// The library: every song you've added, by song, album or artist. A song is
// played with a double-click (or Enter); right-click for everything else.
import { useMemo, useState } from "react";
import { albumsOf, artistsOf, byArtist, splitArtists, totalTime, useMusic, type Album, type Artist } from "../lib/music";
import { playAll, playShuffled, setState, toast, updateSettings, useStore, type LibraryAt } from "../lib/store";
import { api } from "../lib/api";
import type { Track } from "../lib/types";
import { BackButton, Cover, RowButton } from "../components/Controls";
import { IconFolder, IconPlay, IconPlus, IconShuffle, IconX, IconPencil } from "../components/Icons";
import { PrepareButton, PrepareStrip, usePrepared } from "../components/Prepare";
import { editDetails } from "../components/EditDetails";
import { CardGrid } from "../components/CardGrid";
import { SongTable } from "../components/SongTable";
import { pickFiles } from "./FeelView";
import { textMatches, useSongSearch } from "../lib/search";
import { copiesIn } from "../lib/duplicates";
import { SearchShowcase } from "../components/SearchShowcase";
import { tx, txn } from "../i18n";
import { shortcut } from "../lib/os";

const go = (libraryAt: LibraryAt) => setState({ libraryAt });

function Tabs({ at }: { at: LibraryAt["tab"] }) {
  const tab = (id: "songs" | "albums" | "artists", label: string) => (
    <button className={`lib-tab ${at === id || (id === "albums" && at === "album") || (id === "artists" && at === "artist") ? "on" : ""}`} onClick={() => go({ tab: id })}>
      {label}
    </button>
  );
  return (
    <div className="lib-tabs" role="tablist">
      {tab("songs", tx("Songs"))}
      {tab("albums", tx("Albums"))}
      {tab("artists", tx("Artists"))}
    </div>
  );
}

function AlbumCard({ a }: { a: Album }) {
  return (
    <div className="pl-card" data-album={a.key} role="button" tabIndex={0} onClick={() => go({ tab: "album", key: a.key })} onKeyDown={(e) => e.key === "Enter" && go({ tab: "album", key: a.key })}>
      <div className="pl-card-art">
        <Cover path={a.cover} size={168} />
        <RowButton className="pl-card-play" title={tx("Play {title}", { title: a.title })} onClick={() => playAll(a.songs)}>
          <IconPlay />
        </RowButton>
      </div>
      <div dir="auto" className="pl-card-name ellipsis">{a.title}</div>
      <div dir="auto" className="faint ellipsis">
        {a.artist}
        {a.year ? ` · ${a.year}` : ""}
      </div>
    </div>
  );
}

function ArtistRow({ a }: { a: Artist }) {
  return (
    <button className="artist-row" onClick={() => go({ tab: "artist", name: a.name })}>
      <Cover path={a.cover} size={44} round />
      <span dir="auto" className="ellipsis" style={{ fontWeight: 560 }}>
        {a.name}
      </span>
      <span className="muted">
        {txn(a.songs.length, "{n} song", "{n} songs")}
        {a.albums > 0 && ` · ${txn(a.albums, "{n} album", "{n} albums")}`}
      </span>
    </button>
  );
}

function AlbumPage({ a }: { a: Album }) {
  return (
    <div className="col" style={{ gap: 16 }}>
      <BackButton to={tx("Albums")} onClick={() => go({ tab: "albums" })} />
      <div className="pl-head" data-album={a.key}>
        <Cover path={a.cover} size={150} />
        <div className="col" style={{ gap: 10, minWidth: 0, flex: 1 }}>
          <div className="kicker-sm">{tx("Album")}</div>
          <h1 dir="auto" className="ellipsis">{a.title}</h1>
          <span className="muted">
            {splitArtists(a.artist).map((name, i) => (
              <span key={name}>
                {i > 0 && ", "}
                <button className="link" onClick={() => go({ tab: "artist", name })}>
                  {name}
                </button>
              </span>
            ))}
            {a.year ? ` · ${a.year}` : ""} · {txn(a.songs.length, "{n} song", "{n} songs")} · {totalTime(a.songs)}
          </span>
          <div className="row" style={{ gap: 8 }}>
            <button className="btn primary" onClick={() => playAll(a.songs)}>
              <IconPlay />{" "}{tx("Play")}</button>
            <button className="btn" disabled={a.songs.length < 2} onClick={() => playShuffled(a.songs)}>
              <IconShuffle />{" "}{tx("Shuffle")}</button>
            <button className="btn" onClick={() => editDetails(a.songs)} title={tx("Change the album's name, artist, year or cover")}>
              <IconPencil />{" "}{tx("Edit")}</button>
          </div>
        </div>
      </div>
      <SongTable songs={a.songs} where="library" albumView />
    </div>
  );
}

function ArtistPage({ name, library }: { name: string; library: Track[] }) {
  const songs = useMemo(() => library.filter((t) => !t.error && byArtist(t, name)), [library, name]);
  const albums = useMemo(() => albumsOf(songs), [songs]);
  return (
    <div className="col" style={{ gap: 16 }}>
      <BackButton to={tx("Artists")} onClick={() => go({ tab: "artists" })} />
      <div className="row" style={{ gap: 8, alignItems: "flex-end" }}>
        <div style={{ marginInlineEnd: "auto", minWidth: 0 }}>
          <div className="kicker-sm">{tx("Artist")}</div>
          <h1 dir="auto" className="ellipsis">{name}</h1>
          <div className="muted" style={{ marginTop: 4 }}>
            {txn(songs.length, "{n} song", "{n} songs")}
            {albums.length > 0 && ` · ${txn(albums.length, "{n} album", "{n} albums")}`} · {totalTime(songs)}
          </div>
        </div>
        <button className="btn primary" disabled={!songs.length} onClick={() => playAll(songs)}>
          <IconPlay />{" "}{tx("Play")}</button>
        <button className="btn" disabled={songs.length < 2} onClick={() => playShuffled(songs)}>
          <IconShuffle />{" "}{tx("Shuffle")}</button>
      </div>
      {albums.length > 0 && (
        <>
          <h3 className="pl-section">{tx("Albums")}</h3>
          <CardGrid className="pl-grid" items={albums} card={(a) => <AlbumCard key={a.key} a={a} />} />
        </>
      )}
      <h3 className="pl-section">{tx("Songs")}</h3>
      <SongTable songs={songs} where="library" />
    </div>
  );
}

const folderName = (f: string) => f.split(/[\\/]/).filter(Boolean).pop() ?? f;

/** The folders PalmSong keeps an eye on: new songs put in them join the
 * library by themselves (at start and every ten minutes). */
function FolderStrip() {
  const folders = useStore((s) => s.settings?.folders ?? []);
  if (!folders.length) return null;
  const stop = (f: string) => {
    updateSettings((x) => ({ ...x, folders: (x.folders ?? []).filter((y) => y !== f) }));
    toast(tx("Stopped watching {folder}. Its songs stay in the library.", { folder: folderName(f) }));
  };
  return (
    <div className="folder-strip" title={tx("New songs here are added automatically.")}>
      <span className="folder-strip-label">
        <IconFolder />{" "}{tx("Watching")}</span>
      {folders.map((f) => (
        <span key={f} className="folder-chip" title={f}>
          <span dir="auto" className="ellipsis">{folderName(f)}</span>
          <button className="folder-chip-x" aria-label={tx("Stop watching {folder}", { folder: folderName(f) })} title={tx("Stop watching (its songs stay in the library)")} onClick={() => stop(f)}>
            <IconX />
          </button>
        </span>
      ))}
      <button
        className="link folder-strip-check"
        onClick={() => {
          api.libraryRescan();
          toast(tx("Looking for new songs…"));
        }}
      >{tx("Check now")}</button>
    </div>
  );
}

export function LibraryView() {
  useMusic();
  const library = useStore((s) => s.library);
  const at = useStore((s) => s.libraryAt);
  const [q, setQ] = useState("");
  const [focused, setFocused] = useState(false);
  const ready = usePrepared(library);
  const albums = useMemo(() => albumsOf(library), [library]);
  const artists = useMemo(() => artistsOf(library), [library]);
  const songs = useMemo(() => library.filter((t) => !t.error), [library]);
  const playable = useSongSearch(songs, q);
  const prepared = useStore((s) => s.prepared);
  const copies = useMemo(() => copiesIn(library, prepared).reduce((n, g) => n + g.extra.length, 0), [library, prepared]);

  if (at.tab === "album") {
    const a = albums.find((x) => x.key === at.key);
    if (a) return <AlbumPage a={a} />;
  }
  if (at.tab === "artist") return <ArtistPage name={at.name} library={library} />;

  const tab = at.tab === "album" ? "albums" : at.tab;
  const shownAlbums = albums.filter((a) => textMatches(`${a.title} ${a.artist}`, q));
  const shownArtists = artists.filter((a) => textMatches(a.name, q));

  return (
    <div className="col" style={{ minWidth: 0, gap: 16 }}>
      <div className="row" style={{ gap: 8, alignItems: "flex-end" }}>
        <div style={{ marginInlineEnd: "auto" }}>
          <h1>{tx("Library")}</h1>
          <div className="muted" style={{ marginTop: 4 }}>
            {txn(library.length, "{n} song", "{n} songs")} · {txn(albums.length, "{n} album", "{n} albums")} · {txn(artists.length, "{n} artist", "{n} artists")}
            {ready > 0 && " · " + txn(ready, "{n} ready for Song mode", "{n} ready for Song mode")}
            {copies > 0 && (
              <>
                {" · "}
                <button className="link" onClick={() => setState({ duplicatesOpen: true })} title={tx("See the copies and keep the best one")}>
                  {txn(copies, "{n} extra copy", "{n} extra copies")}
                </button>
              </>
            )}
            {library.some((t) => t.error) && " · " + txn(library.filter((t) => t.error).length, "{n} can't be played", "{n} can't be played")}
          </div>
        </div>
        <button className="btn" onClick={() => pickFiles(false)}>
          <IconPlus />{" "}{tx("Files")}</button>
        <button className="btn" onClick={() => pickFiles(true)} title={tx("Add a folder and keep it up to date")}>
          <IconFolder />{" "}{tx("Folder")}</button>
      </div>
      <div className="row" style={{ gap: 10, flexWrap: "wrap" }}>
        <Tabs at={tab} />
        <div className="search-wrap" style={{ marginInlineEnd: "auto", flex: "1 1 160px", maxWidth: 340 }}>
          <input
            id="library-search"
            className="search"
            placeholder={tx("Search songs, artists, albums or lyrics ({shortcut})", { shortcut: shortcut("F") })}
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
            onKeyDown={(e) => e.key === "Escape" && (e.currentTarget as HTMLInputElement).blur()}
          />
          {focused && !q && library.length > 0 && <SearchShowcase library={library} onPick={setQ} />}
        </div>
        <div className="row" style={{ gap: 10, padding: 0, flex: "none", marginInlineStart: "auto" }}>
        {tab === "songs" && <PrepareButton list={playable} filtered={!!q} />}
        <button className="btn" disabled={playable.length < 2} onClick={() => playShuffled(playable)}>
          <IconShuffle />{" "}{tx("Shuffle")}</button>
        <button className="btn primary" disabled={!playable.length} onClick={() => playAll(playable)}>
          <IconPlay />{" "}{tx("Play all")}</button>
        </div>
      </div>
      <FolderStrip />
      <PrepareStrip />
      {library.length === 0 ? (
        <div className="card" style={{ padding: 40, textAlign: "center" }}>
          <h2>{tx("Your library is empty")}</h2>
          <div className="muted" style={{ marginTop: 6 }}>{tx("Drag in files or folders. Your files stay where they are.")}</div>
        </div>
      ) : tab === "songs" ? (
        <SongTable songs={library} query={q} where="library" />
      ) : tab === "albums" ? (
        shownAlbums.length ? (
          <CardGrid className="pl-grid" items={shownAlbums} card={(a) => <AlbumCard key={a.key} a={a} />} />
        ) : (
          <div className="faint lib-empty">{q ? tx("No album matches “{q}”.", { q }) : tx("No songs have an album in their tags.")}</div>
        )
      ) : shownArtists.length ? (
        <CardGrid className="artist-list" items={shownArtists} card={(a) => <ArtistRow key={a.name} a={a} />} />
      ) : (
        <div className="faint lib-empty">{tx("No artist matches “{q}”.", { q })}</div>
      )}
    </div>
  );
}

