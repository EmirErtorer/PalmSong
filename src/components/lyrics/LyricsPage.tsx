// What surrounds the words on the Lyrics page: the song's blurred cover, its
// name, and the settings a button away. And what shows while there are none.
import { useState, type ReactNode } from "react";
import { backdropUrl, coverUrl } from "../../lib/api";
import { openPicker, useStore } from "../../lib/store";
import type { LyricsState } from "../../lib/types";
import { HideButton, useDismiss } from "../Controls";
import { IconSliders } from "../Icons";
import { LyricsSettings } from "./LyricsSettings";

/** The settings' open state, and the button for them. */
export function useSettingsPanel() {
  const [open, setOpen] = useState(false);
  useDismiss(open, () => setOpen(false), [".lyrics-page-settings", ".lyrics-settings-toggle"]);
  const button = (
    <button className={`lyrics-toggle lyrics-settings-toggle ${open ? "on" : ""}`} aria-pressed={open} onClick={() => setOpen(!open)} title="Writing, timing and translating lyrics">
      <IconSliders />
      <span>Settings</span>
    </button>
  );
  return { open, setOpen, button };
}

export function LyricsPage({ settings, bar, children }: { settings: ReturnType<typeof useSettingsPanel>; bar?: ReactNode; children: ReactNode }) {
  const track = useStore((s) => s.player?.track);
  const cover = coverUrl(track?.cover);
  return (
    <div className="lyrics-page">
      {track?.cover && <div className="lyrics-full-art" style={{ backgroundImage: `url("${backdropUrl(track.cover)}")` }} />}
      {track && (
        <div className="lyrics-full-head">
          {cover && <img src={cover} alt="" />}
          <div>
            <div className="lyrics-full-title">{track.title}</div>
            <div className="lyrics-full-artist">{track.artist}</div>
          </div>
        </div>
      )}
      {children}
      {bar ?? (
        <div className="lyrics-bar">
          <span />
          <div className="lyrics-tools">{settings.button}</div>
        </div>
      )}
      {settings.open && (
        <div className="lyrics-page-settings">
          <LyricsSettings />
        </div>
      )}
    </div>
  );
}

/** On the page only: no song, no lyrics, or not known yet. */
export function NoLyrics({ song, state, onSettings }: { song: boolean; state: LyricsState | null; onSettings: () => void }) {
  if (!song) {
    return (
      <div className="lyrics-page-msg">
        <h2>Play a song to see its words</h2>
        <p>They light up as they're sung, with a translation under each line if you want one.</p>
        <button className="btn primary" onClick={() => openPicker(true)}>
          Choose a song
        </button>
      </div>
    );
  }
  if (state !== "off") {
    return (
      <div className="lyrics-page-msg">
        <p>Getting the words…</p>
      </div>
    );
  }
  return (
    <div className="lyrics-page-msg">
      <h2>This song has no lyrics</h2>
      <p>Turn on “Listen to the singing” and PalmSong writes them down while the song is prepared, on this computer.</p>
      <button className="btn primary" onClick={onSettings}>
        Lyrics settings
      </button>
    </div>
  );
}

/** How far PalmSong is with writing them, or that it heard no words. */
export function LyricsProgress({ page, state, path, onHide }: { page: boolean; state: LyricsState; path: string; onHide: () => void }) {
  const ready = useStore((s) => !!s.prepared[path]);
  const work = useStore((s) => s.songProgress[path]);
  const pct = Math.round((work?.progress ?? 0) * 100);
  const text = () => {
    if (state === "noneFound") return "PalmSong listened to this song and heard no words to write down.";
    if (work?.stage === "lyrics") return `Writing the lyrics from the singing… ${pct}%`;
    if (work?.stage) return `Getting the voice out of the song to write its lyrics… ${pct}%`;
    return ready ? "Lyrics for this song are waiting their turn." : "Lyrics will be written when this song is prepared for Song mode.";
  };
  return (
    <div className={page ? "lyrics-page-msg" : "lyrics"}>
      <div className="lyrics-wait muted">{text()}</div>
      {work?.stage && state === "waiting" && (
        <div className="progress lyrics-progress">
          <div className="progress-fill" style={{ width: `${pct}%` }} />
        </div>
      )}
      {!page && <HideButton hidden={false} onToggle={onHide} name="Lyrics" title="Hide this" />}
    </div>
  );
}
