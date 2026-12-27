// Settings card: let PalmSong write lyrics for songs that have none.
import { useEffect, useState } from "react";
import { api } from "../../lib/api";
import { askConfirm, setState, toast, updateSettings, useStore } from "../../lib/store";
import type { LyricsModelName, LyricsOn, LyricsWrites } from "../../lib/types";
import { openTranslation } from "../TranslationWindow";
import { Segmented, Toggle } from "../Controls";
import { fromRust, num, percent, tx } from "../../i18n";
import { howFar, whyStopped } from "../../lib/downloads";
import { isMac } from "../../lib/os";

const whisper = (model: string) => tx("{model} by {maker}", { model, maker: "OpenAI" });

export const LYRICS_MODELS: Record<LyricsModelName, { label: string; about: string; source: string; mb: number }> = {
  turbo: { label: tx("Accurate"), about: tx("Gets more words right. {size} MB, and slower on older computers.", { size: 574 }), source: whisper("Whisper Large v3 Turbo"), mb: 574 },
  small: { label: tx("Fast"), about: tx("Gets more words wrong, but is quicker. {size} MB.", { size: 190 }), source: whisper("Whisper Small"), mb: 190 },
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

  const set = (patch: { writeLyrics?: boolean; lyricsModel?: LyricsModelName; lyricsOn?: LyricsOn }) =>
    updateSettings((x) => ({ ...x, ...patch }));

  const deleteModel = async () => {
    const ok = await askConfirm({
      title: tx("Delete the “{name}” lyrics model?", { name: LYRICS_MODELS[model].label }),
      text: tx("This frees {size} MB. Lyrics PalmSong already wrote stay. New songs get none until you download it again.", { size: Math.round(mine?.sizeMb ?? 0) }),
      yes: tx("Delete"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.lyricsModelDelete(model);
      setState({ lyricsModel: await api.lyricsModelStatus(model) });
    } catch (e) {
      toast(fromRust(e), "error");
    }
  };

  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Lyrics")}</h3>
      </div>
      <div className="setting">
        <div className="setting-text">
          <div className="setting-title">{tx("Listen to the singing for lyrics")}</div>
          <div className="setting-sub">{tx("Writes lyrics for songs that have none, and times the ones that aren't timed. Some words will be wrong. Everything stays on this computer.")}</div>
        </div>
        <Toggle label={tx("Listen to the singing for lyrics")} on={on} onChange={(v) => set({ writeLyrics: v })} />
      </div>
      {on && (
        <>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">{tx("Model")}</div>
              <div className="setting-sub">{LYRICS_MODELS[model].about}</div>
              <div className="setting-sub source">{LYRICS_MODELS[model].source}</div>
            </div>
            <Segmented<LyricsModelName>
              id="lyrics-model"
              value={model}
              options={(Object.keys(LYRICS_MODELS) as LyricsModelName[]).map((m) => ({ value: m, label: LYRICS_MODELS[m].label }))}
              onChange={(m) => set({ lyricsModel: m })}
            />
          </div>
          <RunsOn model={model} on={s.lyricsOn ?? "auto"} onChange={(lyricsOn) => set({ lyricsOn })} />
          <div className="setting">
            {mine?.installed ? (
              <>
                <div className="setting-text">
                  <div className="setting-title">{tx("Ready")}</div>
                  <div className="setting-sub">{tx("Songs without lyrics get them after they're prepared, or the next time you play them. The model stays when PalmSong updates.")}</div>
                </div>
                <button className="btn small" onClick={deleteModel}>{tx("Delete model")}</button>
              </>
            ) : mine?.downloading ? (
              <div className="setting-text">
                <div className="setting-title">{howFar(mine)}</div>
                <div className="progress" style={{ marginTop: 8 }}>
                  <div className="progress-fill" style={{ width: `${Math.round(mine.progress * 100)}%` }} />
                </div>
              </div>
            ) : (
              <>
                <div className="setting-text">
                  <div className="setting-title">{tx("One download first")}</div>
                  <div className="setting-sub">
                    {mine?.error ? whyStopped(mine) : tx("{size} MB, once. Checked before it's used.", { size: LYRICS_MODELS[model].mb })}
                  </div>
                </div>
                <button className="btn primary" onClick={() => api.lyricsModelDownload(model)}>
                  {mine?.error ? tx("Try again") : tx("Download")}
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

/** What lyrics are written on, and what that comes down to here. */
function RunsOn({ model, on, onChange }: { model: LyricsModelName; on: LyricsOn; onChange: (on: LyricsOn) => void }) {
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
  const about = () => {
    if (on === "processor") return isMac ? tx("Slower, but keeps the graphics chip free. Song mode uses the processor too.") : tx("Slower on most computers, but keeps the graphics card free.");
    if (!writes) return "";
    if (on === "card" && writes.kind !== "chip" && writes.kind !== "noCard") return tx("Always uses the graphics card. If it fails, the processor takes over.");
    return whatWrites(writes);
  };
  return (
    <div className="setting" style={{ flexDirection: "column", alignItems: "flex-start", gap: 10 }}>
      <div className="setting-text">
        <div className="setting-title">{tx("Write lyrics with")}</div>
        <div className="setting-sub">{about()}</div>
      </div>
      <Segmented<LyricsOn>
        id="lyrics-runs-on"
        value={on}
        options={[
          { value: "auto", label: tx("Automatic") },
          { value: "card", label: tx("Graphics card") },
          { value: "processor", label: tx("Processor") },
        ]}
        onChange={onChange}
      />
    </div>
  );
}

function whatWrites(w: LyricsWrites): string {
  switch (w.kind) {
    case "chip":
      return tx("Using your Mac's graphics chip, much faster than the processor.");
    case "noCard":
      return tx("Using the processor. No graphics card found that can do it.");
    case "untried":
      return tx("Tries {card} with your next song and keeps what's faster.", { card: w.card });
    case "card":
      return tx("Using {card}, {n}× as fast as the processor.", { card: w.card, n: w.speed < 10 ? num(w.speed, 1) : num(Math.round(w.speed)) });
    case "processor":
      return tx("Using the processor. {card} is slower or gets words wrong.", { card: w.card });
    case "failed":
      return tx("Using the processor, because {card} kept failing.", { card: w.card });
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
        <div className="setting-title">{tx("Lyrics in your language")}</div>
        <div className="setting-sub">
          {!to || !name
            ? tx("Show each line translated, with the sung words under it. Translated on this computer.")
            : downloading
              ? tx("{language}: downloading {done}", { language: name, done: percent(dl?.progress ?? 0) })
              : ready
                ? tx("Showing lyrics in {language}. Songs get translated as they're prepared.", { language: name })
                : tx("{language} still needs its download.", { language: name })}
        </div>
      </div>
      <button className={to ? "btn" : "btn primary"} onClick={openTranslation}>
        {to ? tx("Change") : tx("Set up")}
      </button>
    </div>
  );
}
