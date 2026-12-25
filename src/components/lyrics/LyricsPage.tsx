// What surrounds the words on the Lyrics page: the song's blurred cover, its
// name, and the settings a button away. And what shows while there are none.
import { useRef, useState, type ReactNode } from "react";
import { api, backdropUrl, coverUrl } from "../../lib/api";
import { openPicker, useStore } from "../../lib/store";
import type { LyricsState } from "../../lib/types";
import { HideButton, useDismiss } from "../Controls";
import { IconSliders } from "../Icons";
import { fmtLeft } from "../Prepare";
import { LyricsSettings } from "./LyricsSettings";

/** The settings' open state, and the button for them. */
export function useSettingsPanel() {
  const [open, setOpen] = useState(false);
  useDismiss(open, () => setOpen(false), [".lyrics-page-settings", ".lyrics-settings-toggle"]);
  const button = (
    <button className={`lyrics-toggle lyrics-settings-toggle ${open ? "on" : ""}`} aria-pressed={open} onClick={() => setOpen(!open)} title="Lyrics settings: writing, timing and translating">
      <IconSliders />
      <span>Settings</span>
    </button>
  );
  return { open, setOpen, button };
}

/** For the band on Feel: the settings open over the controller, above the band's buttons. */
export function BandSettings({ settings }: { settings: ReturnType<typeof useSettingsPanel> }) {
  if (!settings.open) return null;
  return (
    <div className="lyrics-over">
      <div className="lyrics-page-settings">
        <LyricsSettings />
      </div>
    </div>
  );
}

/** On Feel, while there are no words to show tools for. */
export function BandTools({ settings, onHide, title }: { settings: ReturnType<typeof useSettingsPanel>; onHide: () => void; title: string }) {
  return (
    <div className="lyrics-tools band">
      {settings.button}
      <HideButton hidden={false} onToggle={onHide} name="Lyrics" title={title} />
    </div>
  );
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
  const writing = useStore((s) => !!s.settings?.writeLyrics);
  const model = useStore((s) => s.lyricsModel);
  if (!song) {
    return (
      <div className="lyrics-page-msg">
        <h2>Play a song to see its words</h2>
        <p>Lyrics highlight as they're sung. Translation optional.</p>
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
  if (writing && model?.downloading) {
    return (
      <div className="lyrics-page-msg">
        <h2>This song has no lyrics yet</h2>
        <p>PalmSong writes them down once its download is here: {Math.round(model.progress * 100)}%.</p>
      </div>
    );
  }
  if (writing && model) {
    return (
      <div className="lyrics-page-msg">
        <h2>This song has no lyrics</h2>
        <p>PalmSong can write them from the singing. It needs a {Math.round(model.sizeMb)} MB download, once.</p>
        <div className="row">
          <button className="btn primary" onClick={() => api.lyricsModelDownload(model.model)}>
            Download
          </button>
          <button className="btn" onClick={onSettings}>
            Lyrics settings
          </button>
        </div>
      </div>
    );
  }
  return (
    <div className="lyrics-page-msg">
      <h2>This song has no lyrics</h2>
      <p>Turn on “Listen to the singing for lyrics” to add them.</p>
      <button className="btn primary" onClick={onSettings}>
        Lyrics settings
      </button>
    </div>
  );
}

/** "about 6 min left", once enough is written to tell. */
function useTimeLeft(part: number | null) {
  const start = useRef<{ part: number; at: number } | null>(null);
  if (part == null) {
    start.current = null;
    return "";
  }
  const first = (start.current ??= { part, at: performance.now() });
  const done = part - first.part;
  if (done < 0.05 || part >= 1) return "";
  return `, ${fmtLeft((((performance.now() - first.at) / 1000) * (1 - part)) / done)}`;
}

/** Writing the words down, with the graphics card still being tried out or not. */
const isWriting = (stage?: string) => stage === "lyrics" || stage === "lyricsTrial";

/** While PalmSong finds out whether the graphics card or the processor is faster. */
function Trying({ stage }: { stage?: string }) {
  if (stage !== "lyricsTrial") return null;
  return <div className="lyrics-wait muted">Also checking if your graphics card is faster. Only once.</div>;
}

/** What PalmSong is doing for this song's words, and how far it is. */
function useWordsWork(path: string) {
  const ready = useStore((s) => !!s.prepared[path]);
  const work = useStore((s) => s.songProgress[path]);
  const other = useStore((s) => !!s.prepare?.running && s.prepare.running !== path);
  const pct = Math.round((work?.progress ?? 0) * 100);
  const left = useTimeLeft(isWriting(work?.stage) ? work!.progress : null);
  return { ready, stage: work?.stage, other, pct, left };
}

function Progress({ pct }: { pct: number }) {
  return (
    <div className="progress lyrics-progress">
      <div className="progress-fill" style={{ width: `${pct}%` }} />
    </div>
  );
}

/** For words without times: how far finding them is. */
export function TimesProgress({ path }: { path: string }) {
  const { ready, stage, other, pct, left } = useWordsWork(path);
  const text = () => {
    if (isWriting(stage)) return pct ? `Timing the words… ${pct}%${left}` : "Starting to listen to when each word is sung…";
    if (stage) return `Separating the voice first… ${pct}%`;
    if (ready && other) return "Timing these after another song.";
    return ready ? "Timing these soon." : "Lyrics will be timed once the song is prepared.";
  };
  return (
    <>
      <div className="lyrics-wait muted">{text()}</div>
      {stage && <Progress pct={pct} />}
      <Trying stage={stage} />
    </>
  );
}

/** How far PalmSong is with writing them, or that it heard no words. */
export function LyricsProgress(props: { page: boolean; state: LyricsState; path: string; settings: ReturnType<typeof useSettingsPanel>; onHide: () => void }) {
  const { page, state, path, settings, onHide } = props;
  const { ready, stage, other, pct, left } = useWordsWork(path);
  const text = () => {
    if (state === "noneFound") return "No words found in this song.";
    if (isWriting(stage)) return pct ? `Writing the lyrics… ${pct}%${left}` : "Starting on the lyrics…";
    if (stage) return `Separating the voice first… ${pct}%`;
    if (ready && other) return "Getting another song ready first. This song's lyrics come right after.";
    return ready ? "Lyrics for this song are waiting their turn." : "Lyrics will be written when this song is prepared for Song mode.";
  };
  return (
    <div className={page ? "lyrics-page-msg" : "lyrics"}>
      <div className="lyrics-wait muted">{text()}</div>
      {stage && state === "waiting" && <Progress pct={pct} />}
      <Trying stage={stage} />
      {!page && <BandTools settings={settings} onHide={onHide} title="Hide this" />}
    </div>
  );
}
