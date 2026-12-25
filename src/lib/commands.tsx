// What ⌘K can do beyond finding a song: go to a page, an album or a
// playlist, change how it feels, or press one of the player's buttons.
import type { ComponentType } from "react";
import { editDetails } from "../components/EditDetails";
import { shareLyric } from "../components/ShareCard";
import * as I from "../components/Icons";
import { pickFiles } from "../views/FeelView";
import { api } from "./api";
import { feltMode, startListening } from "./listen";
import { albumsOf, artistsOf, isFav, setFav } from "./music";
import { BUILT_IN, songsOf } from "./playlists";
import { fold, textMatches } from "./search";
import { setSleep } from "./sleep";
import { getState, playAll, playShuffled, setState, updateParams, updateSettings, type AppState, type SettingsTab, type ViewId } from "./store";
import type { FeelMode, Track } from "./types";
import { checkForUpdates } from "./updates";
import { tx, txn } from "../i18n";
import { anySound, shortcut as key } from "./os";

export interface Command {
  name: string;
  /** Other words it's found by. */
  also?: string;
  /** What's beside the name: its keys, or how it is now. */
  hint?: string;
  icon: ComponentType;
  run: () => void;
}

/** Words a command is also found by. The English ones work in every language. */
const alsoWords = (english: string) => `${english} ${tx(english)}`;

const go = (view: ViewId, more: Partial<AppState> = {}) => setState({ view, ...more });

function fixed(s: AppState): Command[] {
  const t = s.player?.listening ? null : s.player?.track;
  const set = s.settings;
  const out: Command[] = [
    { name: tx("Feel"), also: alsoWords("page home stage"), hint: key("1"), icon: I.IconWave, run: () => go("feel") },
    { name: tx("Lyrics"), also: alsoWords("page words karaoke"), hint: key("2"), icon: I.IconLyrics, run: () => go("lyrics") },
    { name: tx("Library"), also: alsoWords("page songs"), hint: key("3"), icon: I.IconLibrary, run: () => go("library", { libraryAt: { tab: "songs" } }) },
    { name: tx("Albums"), also: alsoWords("library page"), icon: I.IconAlbum, run: () => go("library", { libraryAt: { tab: "albums" } }) },
    { name: tx("Artists"), also: alsoWords("library page"), icon: I.IconNote, run: () => go("library", { libraryAt: { tab: "artists" } }) },
    { name: tx("Playlists"), also: alsoWords("page"), hint: key("4"), icon: I.IconList, run: () => go("playlists", { playlistOpen: null }) },
    { name: tx("Play along"), also: alsoWords("page game"), hint: key("5"), icon: I.IconGame, run: () => go("game") },
    ...(
      [
        [tx("Controller"), alsoWords("page look skin customise customize appearance")],
        [tx("Controller colour"), alsoWords("color shell paint skin")],
        [tx("Stickers"), alsoWords("controller decorate picture")],
        [tx("Lightbar"), alsoWords("controller light colour color brightness flash led")],
      ] as [string, string][]
    ).map(([name, also], i) => ({ name, also, hint: i ? undefined : key("6"), icon: I.IconController, run: () => go("controller") })),
    ...(
      [
        ["general", tx("Settings"), alsoWords("page preferences updates loudness")],
        ["look", tx("Look"), alsoWords("settings appearance theme colours colors custom corners dark light cover")],
        ["text", tx("Text"), alsoWords("settings size bigger font lyrics readable dyslexia colour color")],
        ["controller", tx("Controller settings"), alsoWords("triggers remote touchpad buttons")],
        ["sync", tx("Sync settings"), alsoWords("delay bluetooth late early")],
        ["check", tx("Controller check"), alsoWords("test working feel settings")],
        ["details", tx("Technical details"), alsoWords("haptics path rumble test signals engine devices outputs")],
        ["data", tx("Storage and backup"), alsoWords("space clear cache restore bug report log settings")],
      ] as [SettingsTab, string, string][]
    ).map(([settingsTab, name, also]) => ({ name, also, hint: settingsTab === "general" ? key("7") : undefined, icon: I.IconSliders, run: () => go("settings", { settingsTab }) })),
    { name: tx("Shuffle everything"), also: alsoWords("play all random mix"), icon: I.IconShuffle, run: () => playShuffled(getState().library) },
    { name: tx("Queue"), also: alsoWords("up next"), hint: key("L"), icon: I.IconQueue, run: () => setState({ queueOpen: true }) },
    { name: tx("Add files"), also: alsoWords("songs music import"), icon: I.IconPlus, run: () => pickFiles(false) },
    { name: tx("Add a folder"), also: alsoWords("songs music import"), icon: I.IconFolder, run: () => pickFiles(true) },
    { name: tx("Songs you have more than once"), also: alsoWords("duplicates copies double"), icon: I.IconList, run: () => setState({ duplicatesOpen: true }) },
    { name: tx("Check for updates"), also: alsoWords("version newest download"), hint: s.update?.version, icon: I.IconDownload, run: checkForUpdates },
  ];
  if (s.canListen && !s.player?.listening) {
    out.push({ name: anySound, also: alsoWords("listen spotify youtube"), icon: I.IconListen, run: () => startListening({ app: null }) });
  }
  if (t) {
    const fav = isFav(t.id);
    const playing = s.player?.state === "playing";
    out.push(
      { name: playing ? tx("Pause") : tx("Play"), also: alsoWords("stop resume"), hint: tx("Space"), icon: playing ? I.IconPause : I.IconPlay, run: () => api.transport("toggle") },
      { name: tx("Next song"), also: alsoWords("skip"), hint: key("→"), icon: I.IconNext, run: () => api.transport("next") },
      { name: tx("Previous song"), also: alsoWords("back"), hint: key("←"), icon: I.IconPrev, run: () => api.transport("prev") },
      { name: fav ? tx("Remove from Favourites") : tx("Add to Favourites"), also: alsoWords("favorite heart like love"), hint: t.title, icon: I.IconHeart, run: () => setFav([t.id], !fav) },
      { name: tx("Share a lyric"), also: alsoWords("card picture video clip story instagram post"), hint: t.title, icon: I.IconShare, run: () => shareLyric(t) },
      { name: tx("Edit details"), also: alsoWords("tags title artist album cover picture"), hint: t.title, icon: I.IconPencil, run: () => editDetails([t]) },
      { name: tx("Stop when this song ends"), also: alsoWords("sleep timer"), icon: I.IconMoon, run: () => setSleep("song") },
      ...[15, 30, 60].map((m) => ({ name: txn(m, "Stop in {n} minute", "Stop in {n} minutes"), also: alsoWords("sleep timer"), icon: I.IconMoon, run: () => setSleep(m) })),
    );
  }
  if (set) {
    const felt = feltMode(s);
    for (const [mode, name] of [["song", tx("Song mode")], ["subwoofer", tx("Subwoofer mode")], ["beat", tx("Beat mode")], ["hybrid", tx("Hybrid mode")]] as [FeelMode, string][]) {
      if (mode === "song" && s.player?.listening) continue;
      out.push({ name, also: alsoWords("feel haptics"), hint: felt === mode ? tx("On") : undefined, icon: I.IconPulse, run: () => updateParams((p) => ({ ...p, mode })) });
    }
    const on = (v: boolean) => (v ? tx("On") : tx("Off"));
    out.push(
      { name: tx("Shuffle"), also: alsoWords("random"), hint: on(set.shuffle), icon: I.IconShuffle, run: () => updateSettings((x) => ({ ...x, shuffle: !x.shuffle })) },
      { name: tx("Repeat the song"), also: alsoWords("loop one"), hint: on(set.repeat === "one"), icon: I.IconRepeat, run: () => updateSettings((x) => ({ ...x, repeat: x.repeat === "one" ? "off" : "one" })) },
      ...(["dark", "light", "system"] as const).map((theme) => ({
        name: theme === "system" ? tx("Appearance like the system") : theme === "light" ? tx("Light appearance") : tx("Dark appearance"),
        also: alsoWords("theme mode colour color"),
        hint: (set.theme ?? "dark") === theme ? tx("On") : undefined,
        icon: I.IconLight,
        run: () => updateSettings((x) => ({ ...x, theme })),
      })),
    );
  }
  return out;
}

/** Albums, artists and playlists by name. */
function places(s: AppState, q: string): Command[] {
  const hit = (name: string) => textMatches(name, q);
  const open = (name: string, hint: string, icon: ComponentType, run: () => void): Command => ({ name, hint, icon, run });
  const songs = (list: Track[]) => txn(list.length, "{n} song", "{n} songs");
  return [
    ...[...BUILT_IN, ...s.playlists]
      .filter((p) => hit(p.name))
      .flatMap((p) => {
        const list = songsOf(p, s.library, s.prepared);
        return [
          open(p.name, tx("Playlist · {list}", { list: songs(list) }), I.IconList, () => go("playlists", { playlistOpen: p.id })),
          ...(list.length ? [open(tx("Play {name}", { name: p.name }), tx("Playlist"), I.IconPlay, () => playAll(list))] : []),
        ];
      }),
    ...artistsOf(s.library)
      .filter((a) => hit(a.name))
      .slice(0, 3)
      .map((a) => open(a.name, tx("Artist"), I.IconNote, () => go("library", { libraryAt: { tab: "artist", name: a.name } }))),
    ...albumsOf(s.library)
      .filter((a) => hit(a.title))
      .slice(0, 3)
      .map((a) => open(a.title, tx("Album · {artist}", { artist: a.artist }), I.IconAlbum, () => go("library", { libraryAt: { tab: "album", key: a.key } }))),
  ];
}

/** Every typed word starts one of the text's. */
const begins = (text: string, q: string) => {
  const t = ` ${fold(text)}`;
  return fold(q).split(" ").every((w) => t.includes(` ${w}`));
};

/** Things to do that match what was typed, the closest names first. */
export function commandsFor(q: string, max = 6): Command[] {
  const s = getState();
  const typed = q.trim().toLowerCase();
  if (typed.length < 2) return [];
  const found = fixed(s).filter((c) => begins(`${c.name} ${c.also ?? ""}`, q));
  // A name that starts with it, then a name with it, then the other words.
  const far = (c: Command) => (c.name.toLowerCase().startsWith(typed) ? 0 : textMatches(c.name, q) ? 1 : 2);
  return [...found, ...places(s, q)].sort((a, b) => far(a) - far(b)).slice(0, max);
}
