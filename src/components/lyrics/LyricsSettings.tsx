// Settings card: let PalmSong write lyrics for songs that have none.
import { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { isMac } from "../../lib/os";
import { askConfirm, setState, toast, updateSettings, useStore } from "../../lib/store";
import type { LyricsModelName, LyricsWrites } from "../../lib/types";
import { openTranslation } from "../TranslationWindow";
import { Segmented, Toggle } from "../Controls";

export const LYRICS_MODELS: Record<LyricsModelName, { label: string; about: string; mb: number }> = {
  turbo: { label: "Better", about: "Whisper Large v3 Turbo. Gets more words right.", mb: 574 },
  small: { label: "Lighter", about: "Whisper Small. Faster and a smaller download, with more mistakes.", mb: 190 },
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

  const set = (patch: { writeLyrics?: boolean; lyricsModel?: LyricsModelName; graphicsCard?: boolean }) =>
    updateSettings((x) => ({ ...x, ...patch }));

  const deleteModel = async () => {
    const ok = await askConfirm({
      title: `Delete the ${LYRICS_MODELS[model].label.toLowerCase()} lyrics model?`,
      text: `This frees ${Math.round(mine?.sizeMb ?? 0)} MB. Lyrics PalmSong already wrote stay. New songs get none until you download it again.`,
      yes: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.lyricsModelDelete(model);
      setState({ lyricsModel: await api.lyricsModelStatus(model) });
    } catch (e) {
      toast(String(e), "error");
    }
  };

  return (
    <div className="card">
      <div className="card-head">
        <h3>Lyrics</h3>
      </div>
      <div className="setting">
        <div className="setting-text">
          <div className="setting-title">Listen to the singing for lyrics</div>
          <div className="setting-sub">
            Once a song is prepared for Song mode, PalmSong listens to the singing. The song plays meanwhile. Songs without lyrics get them written down; songs whose lyrics have no times get each word timed to when it's sung. Lyrics in an .lrc file or in the song itself always come first. Written words have mistakes, mostly on shouted or heavily processed vocals. The words stay on this computer.
          </div>
        </div>
        <Toggle label="Listen to the singing for lyrics" on={on} onChange={(v) => set({ writeLyrics: v })} />
      </div>
      {on && (
        <>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Model</div>
              <div className="setting-sub">{LYRICS_MODELS[model].about}</div>
            </div>
            <Segmented<LyricsModelName>
              id="lyrics-model"
              value={model}
              options={(Object.keys(LYRICS_MODELS) as LyricsModelName[]).map((m) => ({ value: m, label: LYRICS_MODELS[m].label }))}
              onChange={(m) => set({ lyricsModel: m })}
            />
          </div>
          <RunsOn model={model} card={s.graphicsCard ?? true} onChange={(graphicsCard) => set({ graphicsCard })} />
          <div className="setting">
            {mine?.installed ? (
              <>
                <div className="setting-text">
                  <div className="setting-title">Ready</div>
                  <div className="setting-sub">
                    Songs without lyrics get them after they're prepared, or the next time you play them. The model stays when PalmSong updates.
                  </div>
                </div>
                <button className="btn small" onClick={deleteModel}>
                  Delete model
                </button>
              </>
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
                    {mine?.error ? `That didn't work: ${mine.error}` : `${LYRICS_MODELS[model].mb} MB, once. Checked before it's used.`}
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
      <Translation to={s.translateTo ?? null} />
    </div>
  );
}

/** Whether lyrics may be written on the graphics card, and what writes them now. */
function RunsOn({ model, card, onChange }: { model: LyricsModelName; card: boolean; onChange: (card: boolean) => void }) {
  const [writes, setWrites] = useState<LyricsWrites | null>(null);
  useEffect(() => {
    let here = true;
    const ask = () => api.lyricsWrittenOn(model).then((w) => here && setWrites(w));
    ask();
    // The trial can end while this page is open.
    const again = setInterval(ask, 10_000);
    return () => {
      here = false;
      clearInterval(again);
    };
  }, [model]);
  return (
    <div className="setting">
      <div className="setting-text">
        <div className="setting-title">Write lyrics with</div>
        <div className="setting-sub">{card ? (writes ? whatWrites(writes) : "") : `Only the processor. ${isMac ? "Slower, but it leaves the graphics chip" : "It can be slower, but it leaves the graphics card"} free for other apps.`}</div>
      </div>
      <Segmented<"auto" | "processor">
        id="lyrics-runs-on"
        value={card ? "auto" : "processor"}
        options={[
          { value: "auto", label: "Automatic" },
          { value: "processor", label: "Processor only" },
        ]}
        onChange={(v) => onChange(v === "auto")}
      />
    </div>
  );
}

function whatWrites(w: LyricsWrites): string {
  switch (w.kind) {
    case "chip":
      return "Your Mac's graphics chip does it, much faster than the processor.";
    case "noCard":
      return "The processor does it: PalmSong found no graphics card it can use.";
    case "untried":
      return `PalmSong tries ${w.card} and the processor with the next song that needs lyrics, and keeps the faster one.`;
    case "card":
      return `${w.card} does it, about ${w.speed < 10 ? w.speed.toFixed(1) : Math.round(w.speed)} times as fast as the processor.`;
    case "processor":
      return `The processor does it: it's the better one here, compared with ${w.card}.`;
    case "failed":
      return `The processor does it, as ${w.card} kept failing. PalmSong tries it again in a few weeks.`;
  }
}

/** Translating lyrics: which language, and the window that sets it up. */
function Translation({ to }: { to: string | null }) {
  const [name, setName] = useState<string | null>(null);
  const [ready, setReady] = useState(false);
  const dl = useStore((st) => st.translationDl);
  const open = useStore((st) => st.translationOpen);
  useEffect(() => {
    api.translationCatalog().then((c) => {
      const l = c.to.find((x) => x.code === to);
      setName(l ? l.ownName : null);
      setReady(!!l?.installed);
    });
  }, [to, open, dl?.installed]);
  const downloading = dl?.downloading && dl.kind === "to" && dl.lang === to;
  return (
    <div className="setting">
      <div className="setting-text">
        <div className="setting-title">Lyrics in your language</div>
        <div className="setting-sub">
          {!to || !name
            ? "Show each line translated, with the sung words under it. Translated on this computer."
            : downloading
              ? `${name}: downloading ${Math.round((dl?.progress ?? 0) * 100)}%`
              : ready
                ? `Showing lyrics in ${name}. Songs get translated as they're prepared.`
                : `${name} still needs its download.`}
        </div>
      </div>
      <button className={to ? "btn" : "btn primary"} onClick={openTranslation}>
        {to ? "Change" : "Set up"}
      </button>
    </div>
  );
}
