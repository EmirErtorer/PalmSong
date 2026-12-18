// The library: every song you've added, by song, album or artist. A song is
// played with a double-click (or Enter); right-click for everything else.
import { useMemo, useState } from "react";
import { albumsOf, artistsOf, byArtist, splitArtists, totalTime, useMusic, type Album } from "../lib/music";
import { playAll, playShuffled, setState, toast, updateSettings, useStore, type LibraryAt } from "../lib/store";
import { api } from "../lib/api";
import type { Track } from "../lib/types";
import { BackButton, Cover } from "../components/Controls";
import { IconFolder, IconPlay, IconPlus, IconShuffle, IconX, IconPencil } from "../components/Icons";
import { PrepareButton, PrepareStrip, usePrepared } from "../components/Prepare";
import { editDetails } from "../components/EditDetails";
import { SongTable } from "../components/SongTable";
import { pickFiles } from "./FeelView";
import { textMatches, useSongSearch } from "../lib/search";
import { copiesIn } from "../lib/duplicates";
import { shortcut } from "../lib/os";
import { SearchShowcase } from "../components/SearchShowcase";

const go = (libraryAt: LibraryAt) => setState({ libraryAt });

function Tabs({ at }: { at: LibraryAt["tab"] }) {
  const tab = (id: "songs" | "albums" | "artists", label: string) => (
    <button className={`lib-tab ${at === id || (id === "albums" && at === "album") || (id === "artists" && at === "artist") ? "on" : ""}`} onClick={() => go({ tab: id })}>
      {label}
    </button>
  );
  return (
    <div className="lib-tabs" role="tablist">
      {tab("songs", "Songs")}
      {tab("albums", "Albums")}
      {tab("artists", "Artists")}
    </div>
  );
}

function AlbumCard({ a }: { a: Album }) {
  return (
    <div className="pl-card" data-album={a.key} role="button" tabIndex={0} onClick={() => go({ tab: "album", key: a.key })} onKeyDown={(e) => e.key === "Enter" && go({ tab: "album", key: a.key })}>
      <div className="pl-card-art">
        <Cover path={a.cover} size={168} radius={10} />
        <button
          className="pl-card-play"
          title={`Play ${a.title}`}
          onClick={(e) => {
            e.stopPropagation();
            playAll(a.songs);
          }}
        >
          <IconPlay />
        </button>
      </div>
      <div className="pl-card-name ellipsis">{a.title}</div>
      <div className="faint ellipsis">
        {a.artist}
        {a.year ? ` · ${a.year}` : ""}
      </div>
    </div>
  );
}

function AlbumPage({ a }: { a: Album }) {
  return (
    <div className="col" style={{ gap: 16 }}>
      <BackButton to="Albums" onClick={() => go({ tab: "albums" })} />
      <div className="pl-head" data-album={a.key}>
        <Cover path={a.cover} size={150} radius={10} />
        <div className="col" style={{ gap: 10, minWidth: 0, flex: 1 }}>
          <div className="kicker-sm">Album</div>
          <h1 className="ellipsis">{a.title}</h1>
          <span className="muted">
            {splitArtists(a.artist).map((name, i) => (
              <span key={name}>
                {i > 0 && ", "}
                <button className="link" onClick={() => go({ tab: "artist", name })}>
                  {name}
                </button>
              </span>
            ))}
            {a.year ? ` · ${a.year}` : ""} · {a.songs.length} {a.songs.length === 1 ? "song" : "songs"} · {totalTime(a.songs)}
          </span>
          <div className="row" style={{ gap: 8 }}>
            <button className="btn primary" onClick={() => playAll(a.songs)}>
              <IconPlay /> Play
            </button>
            <button className="btn" disabled={a.songs.length < 2} onClick={() => playShuffled(a.songs)}>
              <IconShuffle /> Shuffle
            </button>
            <button className="btn" onClick={() => editDetails(a.songs)} title="Change the album's name, artist, year or cover">
              <IconPencil /> Edit
            </button>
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
      <BackButton to="Artists" onClick={() => go({ tab: "artists" })} />
      <div className="row" style={{ gap: 8, alignItems: "flex-end" }}>
        <div style={{ marginRight: "auto", minWidth: 0 }}>
          <div className="kicker-sm">Artist</div>
          <h1 className="ellipsis">{name}</h1>
          <div className="muted" style={{ marginTop: 4 }}>
            {songs.length} {songs.length === 1 ? "song" : "songs"}
            {albums.length > 0 && ` · ${albums.length} ${albums.length === 1 ? "album" : "albums"}`} · {totalTime(songs)}
          </div>
        </div>
        <button className="btn primary" disabled={!songs.length} onClick={() => playAll(songs)}>
          <IconPlay /> Play
        </button>
        <button className="btn" disabled={songs.length < 2} onClick={() => playShuffled(songs)}>
          <IconShuffle /> Shuffle
        </button>
      </div>
      {albums.length > 0 && (
        <>
          <h3 className="pl-section">Albums</h3>
          <div className="pl-grid">
            {albums.map((a) => (
              <AlbumCard key={a.key} a={a} />
            ))}
          </div>
        </>
      )}
      <h3 className="pl-section">Songs</h3>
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
    toast(`Stopped watching ${folderName(f)}. Its songs stay in the library.`);
  };
  return (
    <div className="folder-strip" title="New songs put in these folders join the library by themselves, at start and every ten minutes. Moved songs keep their playlists.">
      <span className="folder-strip-label">
        <IconFolder /> Watching
      </span>
      {folders.map((f) => (
        <span key={f} className="folder-chip" title={f}>
          <span className="ellipsis">{folderName(f)}</span>
          <button className="folder-chip-x" aria-label={`Stop watching ${folderName(f)}`} title="Stop watching (its songs stay in the library)" onClick={() => stop(f)}>
            <IconX />
          </button>
        </span>
      ))}
      <button
        className="link folder-strip-check"
        onClick={() => {
          api.libraryRescan();
          toast("Looking for new songs…");
        }}
      >
        Check now
      </button>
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
        <div style={{ marginRight: "auto" }}>
          <h1>Library</h1>
          <div className="muted" style={{ marginTop: 4 }}>
            {library.length} {library.length === 1 ? "song" : "songs"} · {albums.length} {albums.length === 1 ? "album" : "albums"} · {artists.length}{" "}
            {artists.length === 1 ? "artist" : "artists"}
            {ready > 0 && ` · ${ready} ready for Song mode`}
            {copies > 0 && (
              <>
                {" · "}
                <button className="link" onClick={() => setState({ duplicatesOpen: true })} title="See the copies and keep the best one">
                  {copies} {copies === 1 ? "extra copy" : "extra copies"}
                </button>
              </>
            )}
            {library.some((t) => t.error) && ` · ${library.filter((t) => t.error).length} can't be played`}
          </div>
        </div>
        <button className="btn" onClick={() => pickFiles(false)}>
          <IconPlus /> Files
        </button>
        <button className="btn" onClick={() => pickFiles(true)} title="Add a folder; new songs put in it later are added too">
          <IconFolder /> Folder
        </button>
      </div>
      <div className="row" style={{ gap: 10 }}>
        <Tabs at={tab} />
        <div className="search-wrap" style={{ marginRight: "auto" }}>
          <input
            id="library-search"
            className="search"
            placeholder={`Search songs, artists, albums or lyrics  (${shortcut("F")})`}
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
            onKeyDown={(e) => e.key === "Escape" && (e.currentTarget as HTMLInputElement).blur()}
          />
          {focused && !q && library.length > 0 && <SearchShowcase library={library} onPick={setQ} />}
        </div>
        {tab === "songs" && <PrepareButton list={playable} filtered={!!q} />}
        <button className="btn" disabled={playable.length < 2} onClick={() => playShuffled(playable)}>
          <IconShuffle /> Shuffle
        </button>
        <button className="btn primary" disabled={!playable.length} onClick={() => playAll(playable)}>
          <IconPlay /> Play all
        </button>
      </div>
      <FolderStrip />
      <PrepareStrip />
      {library.length === 0 ? (
        <div className="card" style={{ padding: 40, textAlign: "center" }}>
          <h2>Your library is empty</h2>
          <div className="muted" style={{ marginTop: 6 }}>
            Drag files or folders onto the window, or use the buttons above. Your files stay where they are, and folders you add are watched for new songs.
          </div>
        </div>
      ) : tab === "songs" ? (
        <SongTable songs={library} query={q} where="library" />
      ) : tab === "albums" ? (
        shownAlbums.length ? (
          <div className="pl-grid">
            {shownAlbums.map((a) => (
              <AlbumCard key={a.key} a={a} />
            ))}
          </div>
        ) : (
          <div className="faint lib-empty">{q ? `No album matches “${q}”.` : "No songs have an album in their tags."}</div>
        )
      ) : (
        <div className="artist-list">
          {shownArtists.map((a) => (
            <button key={a.name} className="artist-row" onClick={() => go({ tab: "artist", name: a.name })}>
              <Cover path={a.cover} size={44} radius={22} />
              <span className="ellipsis" style={{ fontWeight: 560 }}>
                {a.name}
              </span>
              <span className="muted">
                {a.songs.length} {a.songs.length === 1 ? "song" : "songs"}
                {a.albums > 0 && ` · ${a.albums} ${a.albums === 1 ? "album" : "albums"}`}
              </span>
            </button>
          ))}
          {!shownArtists.length && <div className="faint lib-empty">No artist matches “{q}”.</div>}
        </div>
      )}
    </div>
  );
}

