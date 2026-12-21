// What to download, asked the first time a song plays: the model for Song mode and the one that
// writes lyrics. Nothing comes without a yes.
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { setState, updateSettings, useStore } from "../lib/store";
import type { LyricsModelName } from "../lib/types";
import { isMac, yourComputer } from "../lib/os";
import { Segmented, Toggle } from "./Controls";
import { LYRICS_MODELS } from "./lyrics/LyricsSettings";
import { Overlay, rise } from "./Sheet";

/** Asks once, with the first song from the library. */
function useFirstSong() {
  const due = useStore((s) => {
    const { settings: x, player: p, model, lyricsModel } = s;
    if (!x || x.askedDownloads || !x.welcomed || s.playing || !model || !lyricsModel) return false;
    const missing = !model.installed || !lyricsModel.installed;
    return missing && !!p?.track && !p.listening && (p.state === "playing" || p.waiting_for_song);
  });
  useEffect(() => {
    if (due) setState({ downloadsOpen: true });
  }, [due]);
}

export function DownloadsWindow() {
  useFirstSong();
  const open = useStore((s) => s.downloadsOpen);
  const close = () => {
    updateSettings((s) => ({ ...s, askedDownloads: true }));
    setState({ downloadsOpen: false });
  };
  return (
    <Overlay open={open} onClose={close}>
      <motion.div className="sheet ask downloads" role="dialog" aria-modal="true" aria-labelledby="downloads-title" {...rise}>
        <Choices close={close} />
      </motion.div>
    </Overlay>
  );
}

function Choices({ close }: { close: () => void }) {
  const needsSong = !useStore((s) => s.model?.installed);
  const needsLyrics = !useStore((s) => s.lyricsModel?.installed);
  const songMb = useStore((s) => Math.round(s.model?.sizeMb ?? 157));
  const [song, setSong] = useState(true);
  const [lyrics, setLyrics] = useState(true);
  const [which, setWhich] = useState<LyricsModelName>(useStore((s) => s.settings?.lyricsModel) ?? "turbo");
  const total = (needsSong && song ? songMb : 0) + (needsLyrics && lyrics ? LYRICS_MODELS[which].mb : 0);

  const download = () => {
    if (needsLyrics) updateSettings((s) => ({ ...s, writeLyrics: lyrics, lyricsModel: which }));
    if (needsSong && song) api.modelDownload();
    if (needsLyrics && lyrics) api.lyricsModelDownload(which);
    close();
  };

  return (
    <>
      <h2 id="downloads-title">Get more out of your songs</h2>
      <div className="muted">PalmSong needs a one-time download for this. It all runs on {yourComputer}; your music is never uploaded.</div>
      <div>
        {needsSong && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Song mode · {songMb} MB</div>
              <div className="setting-sub">Feel the voice, the instruments, the bass and the drums, each in its place. Without it, songs feel like Hybrid: drums over a soft bass.</div>
            </div>
            <Toggle label="Download Song mode" on={song} onChange={setSong} />
          </div>
        )}
        {needsLyrics && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Lyrics · {LYRICS_MODELS[which].mb} MB</div>
              <div className="setting-sub">PalmSong listens to the singing and writes the words of songs that have none.</div>
            </div>
            <Toggle label="Download lyrics" on={lyrics} onChange={setLyrics} />
          </div>
        )}
        {needsLyrics && lyrics && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-sub">
                {LYRICS_MODELS[which].about}
                {which === "turbo" && !isMac && " On an older computer it can take longer than the song. The song plays meanwhile."}
              </div>
            </div>
            <Segmented<LyricsModelName>
              id="downloads-lyrics"
              value={which}
              options={(Object.keys(LYRICS_MODELS) as LyricsModelName[]).map((m) => ({ value: m, label: LYRICS_MODELS[m].label }))}
              onChange={setWhich}
            />
          </div>
        )}
      </div>
      <div className="faint" style={{ fontSize: 12 }}>
        You can change this or download later: lyrics in Settings on the Lyrics page, Song mode on the Feel page.
      </div>
      <div className="row" style={{ justifyContent: "flex-end" }}>
        <button className="btn" onClick={close}>
          Not now
        </button>
        <button className="btn primary" disabled={!total} onClick={download}>
          Download{total ? ` ${total} MB` : ""}
        </button>
      </div>
    </>
  );
}
