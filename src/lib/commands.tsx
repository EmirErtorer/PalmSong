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
import { shortcut as key, thisComputer } from "./os";
import { BUILT_IN, songsOf } from "./playlists";
import { fold, textMatches } from "./search";
import { setSleep } from "./sleep";
import { getState, playAll, playShuffled, setState, updateParams, updateSettings, type AppState, type SettingsTab, type ViewId } from "./store";
import type { FeelMode, Track } from "./types";
import { checkForUpdates } from "./updates";

export interface Command {
  name: string;
  /** Other words it's found by. */
  also?: string;
  /** What's beside the name: its keys, or how it is now. */
  hint?: string;
  icon: ComponentType;
  run: () => void;
}

const go = (view: ViewId, more: Partial<AppState> = {}) => setState({ view, ...more });

function fixed(s: AppState): Command[] {
  const t = s.player?.listening ? null : s.player?.track;
  const set = s.settings;
  const out: Command[] = [
    { name: "Feel", also: "page home stage", hint: key("1"), icon: I.IconWave, run: () => go("feel") },
    { name: "Lyrics", also: "page words karaoke", hint: key("2"), icon: I.IconLyrics, run: () => go("lyrics") },
    { name: "Library", also: "page songs", hint: key("3"), icon: I.IconLibrary, run: () => go("library", { libraryAt: { tab: "songs" } }) },
    { name: "Albums", also: "library page", icon: I.IconAlbum, run: () => go("library", { libraryAt: { tab: "albums" } }) },
    { name: "Artists", also: "library page", icon: I.IconNote, run: () => go("library", { libraryAt: { tab: "artists" } }) },
    { name: "Playlists", also: "page", hint: key("4"), icon: I.IconList, run: () => go("playlists", { playlistOpen: null }) },
    { name: "Play along", also: "page game", hint: key("5"), icon: I.IconGame, run: () => go("game") },
    ...(
      [
        ["Controller", "page look skin customise customize appearance"],
        ["Controller colour", "color shell paint skin"],
        ["Stickers", "controller decorate picture"],
        ["Lightbar", "controller light colour color brightness flash led"],
      ] as [string, string][]
    ).map(([name, also], i) => ({ name, also, hint: i ? undefined : key("6"), icon: I.IconController, run: () => go("controller") })),
    ...(
      [
        ["general", "Settings", "page preferences updates loudness"],
        ["look", "Look", "settings appearance theme colours colors custom corners dark light cover"],
        ["text", "Text", "settings size bigger font lyrics readable dyslexia colour color"],
        ["controller", "Controller settings", "triggers remote touchpad buttons"],
        ["sync", "Sync settings", "delay bluetooth late early"],
        ["check", "Controller check", "test working feel settings"],
        ["details", "Technical details", "haptics path rumble test signals engine devices outputs"],
        ["data", "Storage and backup", "space clear cache restore bug report log settings"],
      ] as [SettingsTab, string, string][]
    ).map(([settingsTab, name, also]) => ({ name, also, hint: settingsTab === "general" ? key("7") : undefined, icon: I.IconSliders, run: () => go("settings", { settingsTab }) })),
    { name: "Shuffle everything", also: "play all random mix", icon: I.IconShuffle, run: () => playShuffled(getState().library) },
    { name: "Queue", also: "up next", hint: key("L"), icon: I.IconQueue, run: () => setState({ queueOpen: true }) },
    { name: "Add files", also: "songs music import", icon: I.IconPlus, run: () => pickFiles(false) },
    { name: "Add a folder", also: "songs music import", icon: I.IconFolder, run: () => pickFiles(true) },
    { name: "Songs you have more than once", also: "duplicates copies double", icon: I.IconList, run: () => setState({ duplicatesOpen: true }) },
    { name: "Check for updates", also: "version newest download", hint: s.update?.version, icon: I.IconDownload, run: checkForUpdates },
  ];
  if (s.canListen && !s.player?.listening) {
    out.push({ name: `Any sound on ${thisComputer}`, also: "listen spotify youtube", icon: I.IconListen, run: () => startListening({ app: null }) });
  }
  if (t) {
    const fav = isFav(t.id);
    const playing = s.player?.state === "playing";
    out.push(
      { name: playing ? "Pause" : "Play", also: "stop resume", hint: "Space", icon: playing ? I.IconPause : I.IconPlay, run: () => api.transport("toggle") },
      { name: "Next song", also: "skip", hint: key("→"), icon: I.IconNext, run: () => api.transport("next") },
      { name: "Previous song", also: "back", hint: key("←"), icon: I.IconPrev, run: () => api.transport("prev") },
      { name: fav ? "Remove from favourites" : "Add to favourites", also: "favorite heart like love", hint: t.title, icon: I.IconHeart, run: () => setFav([t.id], !fav) },
      { name: "Share a lyric", also: "card picture video clip story instagram post", hint: t.title, icon: I.IconShare, run: () => shareLyric(t) },
      { name: "Edit details", also: "tags title artist album cover picture", hint: t.title, icon: I.IconPencil, run: () => editDetails([t]) },
      { name: "Stop when this song ends", also: "sleep timer", icon: I.IconMoon, run: () => setSleep("song") },
      ...[15, 30, 60].map((m) => ({ name: `Stop in ${m} minutes`, also: "sleep timer", icon: I.IconMoon, run: () => setSleep(m) })),
    );
  }
  if (set) {
    const felt = feltMode(s);
    for (const [mode, name] of [["song", "Song mode"], ["subwoofer", "Subwoofer mode"], ["beat", "Beat mode"], ["hybrid", "Hybrid mode"]] as [FeelMode, string][]) {
      if (mode === "song" && s.player?.listening) continue;
      out.push({ name, also: "feel haptics", hint: felt === mode ? "On" : undefined, icon: I.IconPulse, run: () => updateParams((p) => ({ ...p, mode })) });
    }
    const on = (v: boolean) => (v ? "On" : "Off");
    out.push(
      { name: "Shuffle", also: "random", hint: on(set.shuffle), icon: I.IconShuffle, run: () => updateSettings((x) => ({ ...x, shuffle: !x.shuffle })) },
      { name: "Repeat the song", also: "loop one", hint: on(set.repeat === "one"), icon: I.IconRepeat, run: () => updateSettings((x) => ({ ...x, repeat: x.repeat === "one" ? "off" : "one" })) },
      ...(["dark", "light", "system"] as const).map((theme) => ({
        name: theme === "system" ? "Appearance like the system" : `${theme === "light" ? "Light" : "Dark"} appearance`,
        also: "theme mode colour color",
        hint: (set.theme ?? "dark") === theme ? "On" : undefined,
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
  const songs = (list: Track[]) => `${list.length} ${list.length === 1 ? "song" : "songs"}`;
  return [
    ...[...BUILT_IN, ...s.playlists]
      .filter((p) => hit(p.name))
      .flatMap((p) => {
        const list = songsOf(p, s.library, s.prepared);
        return [
          open(p.name, `Playlist · ${songs(list)}`, I.IconList, () => go("playlists", { playlistOpen: p.id })),
          ...(list.length ? [open(`Play ${p.name}`, "Playlist", I.IconPlay, () => playAll(list))] : []),
        ];
      }),
    ...artistsOf(s.library)
      .filter((a) => hit(a.name))
      .slice(0, 3)
      .map((a) => open(a.name, "Artist", I.IconNote, () => go("library", { libraryAt: { tab: "artist", name: a.name } }))),
    ...albumsOf(s.library)
      .filter((a) => hit(a.title))
      .slice(0, 3)
      .map((a) => open(a.title, `Album · ${a.artist}`, I.IconAlbum, () => go("library", { libraryAt: { tab: "album", key: a.key } }))),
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
