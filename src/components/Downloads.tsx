// What to download, asked the first time a song plays: the model for Song mode and the one that
// writes lyrics. Nothing comes without a yes.
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { setState, updateSettings, useStore } from "../lib/store";
import type { LyricsModelName } from "../lib/types";
import { Segmented, Toggle } from "./Controls";
import { LYRICS_MODELS } from "./lyrics/LyricsSettings";
import { Overlay, rise } from "./Sheet";
import { tx } from "../i18n";
import { isMac } from "../lib/os";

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
      <h2 id="downloads-title">{tx("Optional downloads")}</h2>
      <div className="muted">{tx("One-time download. Your music is never uploaded.")}</div>
      <div>
        {needsSong && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">{tx("Song mode · {songMb} MB", { songMb })}</div>
              <div className="setting-sub">{tx("Feel each part of a song. Without it, you get Hybrid.")}</div>
            </div>
            <Toggle label={tx("Download Song mode")} on={song} onChange={setSong} />
          </div>
        )}
        {needsLyrics && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">{tx("Lyrics · {mb} MB", { mb: LYRICS_MODELS[which].mb })}</div>
              <div className="setting-sub">{tx("Adds lyrics to songs that have none.")}</div>
            </div>
            <Toggle label={tx("Download lyrics")} on={lyrics} onChange={setLyrics} />
          </div>
        )}
        {needsLyrics && lyrics && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-sub">
                {LYRICS_MODELS[which].about}
                {which === "turbo" && !isMac && " " + tx("Can be slow on older computers.")}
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
      <div className="faint" style={{ fontSize: 12 }}>{tx("You can change this or download later: lyrics in Settings on the Lyrics page, Song mode on the Feel page.")}</div>
      <div className="row" style={{ justifyContent: "flex-end" }}>
        <button className="btn" onClick={close}>{tx("Not now")}</button>
        <button className="btn primary" disabled={!total} onClick={download}>{total ? tx("Download {total} MB", { total }) : tx("Download")}</button>
      </div>
    </>
  );
}
