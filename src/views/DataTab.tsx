// Settings › Storage and backup: what takes space, one file with everything
// PalmSong knows, and a text for bug reports.
import { open, save } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState } from "react";
import { FoldRow, Row } from "../components/Controls";
import { api } from "../lib/api";
import { LYRICS_MODELS } from "../components/lyrics/LyricsSettings";
import { songSource } from "../lib/downloads";
import { askConfirm, getState, loadPrepared, setState, toast, updateSettings, useStore } from "../lib/store";
import { kept } from "../lib/updates";
import type { BackupContents, BugReport, KeptBackup, KeptModel, Space } from "../lib/types";
import { size } from "../lib/size";
import { fromRust, langTag, lower, tx, txn } from "../i18n";

export function DataTab() {
  return (
    <div className="settings-cols own-heights">
      <div className="col">
        <StorageCard />
      </div>
      <div className="col">
        <BackupCard />
        <ReportCard />
      </div>
    </div>
  );
}

const KINDS: Record<Space["kind"], { name: string; about: string; colour: string; lose?: string }> = {
  models: { name: tx("Downloaded models"), about: tx("For Song mode, writing lyrics and translating them."), colour: "var(--accent)" },
  prepared: {
    name: tx("Prepared songs"),
    about: tx("The beats, melody and drums found in your songs."),
    colour: "#ffb547",
    lose: tx("Songs have to be prepared again before Song mode works for them, which takes a while for a big library."),
  },
  covers: { name: tx("Cover art"), about: tx("Copies of the covers in your songs. “Smaller cover art” in General shrinks them."), colour: "#7a63ff" },
  words: {
    name: tx("Written lyrics and translations"),
    about: tx("Made by PalmSong. Your edits are kept."),
    colour: "#57c7a3",
    lose: tx("PalmSong writes and translates them again when the songs play."),
  },
  leftovers: { name: tx("Leftovers"), about: tx("Old files, and those of songs you removed. Safe to clear."), colour: "#9a8f92", lose: "" },
};

const MODELS: Record<KeptModel["model"], { name: string; source: string; lose: string }> = {
  spleeter: {
    name: tx("Song mode"),
    source: songSource,
    lose: tx("Songs that are already prepared keep working. New ones need the model again."),
  },
  htdemucs: {
    name: tx("Song mode"),
    source: "HT-Demucs",
    lose: tx("Songs that are already prepared keep working. New ones need the model again."),
  },
  turbo: { name: tx("Lyrics, {model}", { model: LYRICS_MODELS.turbo.label }), source: LYRICS_MODELS.turbo.source, lose: tx("Lyrics PalmSong already wrote stay. New songs get none until you download it again.") },
  small: { name: tx("Lyrics, {model}", { model: LYRICS_MODELS.small.label }), source: LYRICS_MODELS.small.source, lose: tx("Lyrics PalmSong already wrote stay. New songs get none until you download it again.") },
  translation: {
    name: tx("Translation"),
    source: tx("{model} by the University of Helsinki", { model: "Opus-MT" }),
    lose: tx("Lyrics show as they're sung until you pick a language again. You can download them again any time."),
  },
};

/** The downloaded models, each with a button to delete it. */
function Models({ all, reload }: { all: KeptModel[]; reload: () => void }) {
  const song = useStore((s) => s.model);
  const lyrics = useStore((s) => s.lyricsModel);
  const translation = useStore((s) => s.translationDl);
  const loading = (m: KeptModel["model"]) =>
    m === "translation" ? !!translation?.downloading : [song, lyrics].some((d) => d?.downloading && d.model === m);
  const remove = async ({ model, bytes }: KeptModel) => {
    const m = MODELS[model];
    const title =
      model === "translation"
        ? tx("Delete all translation models?")
        : model === "turbo" || model === "small"
          ? tx("Delete the “{name}” lyrics model?", { name: LYRICS_MODELS[model].label })
          : tx("Delete the Song mode model?");
    if (!(await askConfirm({ title, text: `${tx("This frees {size}.", { size: size(bytes) })} ${m.lose}`, yes: tx("Delete"), danger: true }))) return;
    try {
      await api.modelDelete(model);
      if (model === "translation") updateSettings((x) => ({ ...x, translateTo: null }));
      const which = getState().settings?.lyricsModel ?? "turbo";
      const [now, words] = await Promise.all([api.modelStatus(), api.lyricsModelStatus(which)]);
      setState({ model: now, lyricsModel: words });
    } catch (e) {
      toast(fromRust(e), "error");
    }
    reload();
  };
  return (
    <>
      {all.map((k) => (
        <Row key={k.model} title={MODELS[k.model].name} sub={MODELS[k.model].source}>
          <span className="muted tabular space-size">{size(k.bytes)}</span>
          <button className="btn" disabled={loading(k.model)} onClick={() => remove(k)}>{tx("Delete")}</button>
        </Row>
      ))}
    </>
  );
}

function StorageCard() {
  const [all, setAll] = useState<Space[] | null>(null);
  const [busy, setBusy] = useState<Space["kind"] | null>(null);
  const [models, setModels] = useState<KeptModel[]>([]);
  const downloading = useStore((s) => !!(s.model?.downloading || s.lyricsModel?.downloading || s.translationDl?.downloading));
  const load = useCallback(() => {
    api.storageInfo().then(setAll, (e) => toast(fromRust(e), "error"));
    api.modelsKept().then(setModels, (e) => toast(fromRust(e), "error"));
  }, []);
  useEffect(load, [load, downloading]);
  const total = all?.reduce((n, s) => n + s.bytes, 0) ?? 0;
  const clear = async (s: Space) => {
    const k = KINDS[s.kind];
    if (k.lose && !(await askConfirm({ title: tx("Clear {what}?", { what: lower(k.name) }), text: `${tx("This frees {size}.", { size: size(s.bytes) })} ${k.lose}`, yes: tx("Clear"), danger: true }))) return;
    setBusy(s.kind);
    try {
      const now = await api.storageClear(s.kind);
      setAll(now);
      toast(tx("Freed {size}", { size: size(s.bytes - (now.find((x) => x.kind === s.kind)?.bytes ?? 0)) }));
      loadPrepared();
    } catch (e) {
      toast(fromRust(e), "error");
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Storage")}</h3>
        <span className="muted">{all ? size(total) : tx("Counting…")}</span>
      </div>
      <div className="space-bar" aria-hidden="true">
        {all?.filter((s) => s.bytes > 0).map((s) => <i key={s.kind} style={{ flexGrow: s.bytes, background: KINDS[s.kind].colour }} />)}
      </div>
      {all?.map((s) => {
        const title = (
          <>
            <i className="space-dot" style={{ background: KINDS[s.kind].colour }} />
            {KINDS[s.kind].name}
          </>
        );
        const value = <span className="muted tabular space-size">{s.bytes ? size(s.bytes) : tx("Empty")}</span>;
        if (s.kind === "models" && models.length)
          return (
            <FoldRow key={s.kind} title={title} sub={KINDS.models.about} value={value}>
              <Models all={models} reload={load} />
            </FoldRow>
          );
        return (
        <Row key={s.kind} title={title} sub={KINDS[s.kind].about}>
          {value}
          {KINDS[s.kind].lose != null && (
            <button className="btn" disabled={!s.bytes || busy != null} onClick={() => clear(s)}>
              {busy === s.kind ? tx("Clearing…") : tx("Clear")}
            </button>
          )}
        </Row>
        );
      })}
      <div className="muted" style={{ fontSize: 12.5 }}>{tx("Your songs stay where they are and aren't counted here.")}</div>
    </div>
  );
}

const FILTERS = [{ name: tx("PalmSong backup"), extensions: ["palmsong"] }];
const listed = (c: BackupContents) => tx("{songs} and {playlists}", { songs: txn(c.songs, "{n} song", "{n} songs"), playlists: txn(c.playlists, "{n} playlist", "{n} playlists") });

function BackupCard() {
  const [busy, setBusy] = useState(false);
  const during = (work: () => Promise<void>) => async () => {
    setBusy(true);
    try {
      await work();
    } catch (e) {
      toast(fromRust(e), "error");
    } finally {
      setBusy(false);
    }
  };
  const make = during(async () => {
    const path = await save({ defaultPath: `PalmSong ${new Date().toLocaleDateString("sv")}.palmsong`, filters: FILTERS });
    if (path) toast(tx("Backed up {what}", { what: listed(await api.backupMake(path, kept())) }));
  });
  const pick = during(async () => {
    const path = await open({ multiple: false, filters: FILTERS });
    if (typeof path === "string") await restore(path);
  });
  const [kepts, setKepts] = useState<KeptBackup[]>([]);
  useEffect(() => {
    api.backupsKept().then(setKepts, () => {});
  }, []);
  const restore = async (path: string) => {
    const c = await api.backupLook(path);
    const away = c.songs - c.here;
    const ok = await askConfirm({
      title: tx("Use this backup?"),
      text: [
        tx("It has {what}, and takes the place of the library, playlists and settings here.", { what: listed(c) }),
        away > 0 && txn(away, "{n} song in it is missing here. Add its folder to restore it.", "{n} songs in it are missing here. Add their folder to restore them."),
        tx("PalmSong starts again afterwards."),
      ]
        .filter(Boolean)
        .join(" "),
      yes: tx("Use it"),
      danger: true,
    });
    if (!ok) return;
    const page = await api.backupRestore(path, kept());
    Object.keys(kept()).forEach((k) => localStorage.removeItem(k));
    for (const [k, v] of Object.entries(page)) localStorage.setItem(k, v);
    await api.startAgain();
  };
  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Backup")}</h3>
      </div>
      <Row title={tx("Save a backup")} sub={tx("One file with your library and its details, playlists, favourites, plays, scores, lyrics and settings. Your songs aren't in it.")}>
        <button className="btn" disabled={busy} onClick={make}>{tx("Save…")}</button>
      </Row>
      <Row title={tx("Use a backup")} sub={tx("Your current data is backed up first.")}>
        <button className="btn" disabled={busy} onClick={pick}>{tx("Choose…")}</button>
      </Row>
      {kepts.length > 0 && (
        <FoldRow title={tx("Automatic backups")} sub={tx("PalmSong makes one before each update and before using a backup. The last three of each are kept.")}>
          {kepts.map((b) => (
            <Row
              key={b.path}
              title={new Date(b.at * 1000).toLocaleString(langTag(), { dateStyle: "medium", timeStyle: "short" })}
              sub={b.update ? tx("Before an update") : tx("Before using a backup")}
            >
              <button className="btn" disabled={busy} onClick={during(() => restore(b.path))}>{tx("Use it")}</button>
            </Row>
          ))}
        </FoldRow>
      )}
    </div>
  );
}

function ReportCard() {
  const [r, setR] = useState<BugReport | null>(null);
  const load = useCallback(() => api.bugReport().then(setR, (e) => toast(fromRust(e), "error")), []);
  const copy = async () => {
    try {
      await api.copyText(r!.text);
      toast(tx("Copied. Paste it into your bug report."));
    } catch (e) {
      toast(fromRust(e), "error");
    }
  };
  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Something went wrong?")}</h3>
      </div>
      <Row title={tx("For a bug report")} sub={tx("Version, controller and recent logs. Nothing is sent.")}>
        {r ? (
          <button className="btn primary" onClick={copy}>{tx("Copy")}</button>
        ) : (
          <button className="btn" onClick={load}>{tx("Show it")}</button>
        )}
      </Row>
      {r && (
        <>
          <pre className="report" tabIndex={0}>
            {r.text}
          </pre>
          <div className="row" style={{ justifyContent: "space-between", gap: 12 }}>
            <span className="muted" style={{ fontSize: 12.5 }}>{tx("May include song names. Check before sharing.")}</span>
            {r.folder && (
              <button className="btn ghost" onClick={() => api.revealFile(r.folder!).catch((e) => toast(fromRust(e), "error"))}>{tx("Show the files")}</button>
            )}
          </div>
        </>
      )}
    </div>
  );
}
