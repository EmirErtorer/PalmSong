// Settings card: let PalmSong write lyrics for songs that have none.
import { useEffect } from "react";
import { api } from "../lib/api";
import { setState, updateSettings, useStore } from "../lib/store";
import type { LyricsModelName } from "../lib/types";
import { Segmented, Toggle } from "./Controls";

const MODELS: Record<LyricsModelName, { label: string; about: string }> = {
  turbo: { label: "Better", about: "Whisper Large v3 Turbo. Gets more words right." },
  small: { label: "Lighter", about: "Whisper Small. Faster and a smaller download, with more mistakes." },
};

export function LyricsSettings() {
  const s = useStore((st) => st.settings)!;
  const status = useStore((st) => st.lyricsModel);
  const on = !!s.writeLyrics;
  const model: LyricsModelName = s.lyricsModel ?? "turbo";
  const mine = status?.model === model ? status : null;

  useEffect(() => {
    api.lyricsModelStatus(model).then((m) => setState({ lyricsModel: m }));
  }, [model]);

  const set = (patch: { writeLyrics?: boolean; lyricsModel?: LyricsModelName }) => updateSettings((x) => ({ ...x, ...patch }));

  return (
    <div className="card">
      <div className="card-head">
        <h3>Lyrics</h3>
      </div>
      <div className="setting">
        <div className="setting-text">
          <div className="setting-title">Write lyrics for songs without them</div>
          <div className="setting-sub">
            While a song is prepared for Song mode, PalmSong listens to the singing and writes down the words, so they light up as they're sung. Lyrics in an .lrc file or in the song itself always come first. It makes mistakes, mostly on shouted or heavily processed vocals. The words stay on this computer.
          </div>
        </div>
        <Toggle label="Write lyrics for songs without them" on={on} onChange={(v) => set({ writeLyrics: v })} />
      </div>
      {on && (
        <>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Model</div>
              <div className="setting-sub">{MODELS[model].about}</div>
            </div>
            <Segmented<LyricsModelName>
              id="lyrics-model"
              value={model}
              options={(Object.keys(MODELS) as LyricsModelName[]).map((m) => ({ value: m, label: MODELS[m].label }))}
              onChange={(m) => set({ lyricsModel: m })}
            />
          </div>
          <div className="setting">
            {mine?.installed ? (
              <div className="setting-text">
                <div className="setting-title">Ready</div>
                <div className="setting-sub">Songs you prepare from now on get lyrics. Songs that are prepared already get them with Prepare all in the library.</div>
              </div>
            ) : mine?.downloading ? (
              <div className="setting-text">
                <div className="setting-title">Downloading {Math.round(mine.progress * 100)}%</div>
                <div className="progress" style={{ marginTop: 8 }}>
                  <div className="progress-fill" style={{ width: `${Math.round(mine.progress * 100)}%` }} />
                </div>
              </div>
            ) : (
              <>
                <div className="setting-text">
                  <div className="setting-title">One download first</div>
                  <div className="setting-sub">
                    {mine?.error ? `That didn't work: ${mine.error}` : `${Math.round(mine?.sizeMb ?? (model === "turbo" ? 574 : 190))} MB, once. Checked before it's used.`}
                  </div>
                </div>
                <button className="btn primary" onClick={() => api.lyricsModelDownload(model)}>
                  {mine?.error ? "Try again" : "Download"}
                </button>
              </>
            )}
          </div>
        </>
      )}
    </div>
  );
}
