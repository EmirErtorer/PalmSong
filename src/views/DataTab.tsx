// Settings › Storage and backup: what takes space, one file with everything
// PalmSong knows, and a text for bug reports.
import { open, save } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { thisComputer, yourComputer } from "../lib/os";
import { askConfirm, loadPrepared, toast } from "../lib/store";
import type { BackupContents, BugReport, Space } from "../lib/types";
import { size } from "../lib/size";

export function DataTab() {
  return (
    <div className="settings-cols">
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

function Row({ title, sub, children }: { title: ReactNode; sub: ReactNode; children?: ReactNode }) {
  return (
    <div className="setting">
      <div className="setting-text">
        <div className="setting-title">{title}</div>
        <div className="setting-sub">{sub}</div>
      </div>
      {children}
    </div>
  );
}

const KINDS: Record<Space["kind"], { name: string; about: string; colour: string; lose?: string }> = {
  models: { name: "Downloaded models", about: "For Song mode, writing lyrics and translating them.", colour: "var(--accent)" },
  prepared: {
    name: "Prepared songs",
    about: "The beats, melody and drums found in your songs.",
    colour: "#ffb547",
    lose: "Songs have to be prepared again before Song mode works for them, which takes a while for a big library.",
  },
  covers: { name: "Cover art", about: "Copies of the covers in your songs. “Smaller cover art” in General shrinks them.", colour: "#7a63ff" },
  words: {
    name: "Written lyrics and translations",
    about: "The ones PalmSong made. Words you edited are beside your songs and stay.",
    colour: "#57c7a3",
    lose: "PalmSong writes and translates them again when the songs play.",
  },
  leftovers: { name: "Leftovers", about: "Files of older versions and covers nothing uses. Safe to clear.", colour: "#9a8f92", lose: "" },
};

function StorageCard() {
  const [all, setAll] = useState<Space[] | null>(null);
  const [busy, setBusy] = useState<Space["kind"] | null>(null);
  useEffect(() => {
    api.storageInfo().then(setAll, (e) => toast(String(e), "error"));
  }, []);
  const total = all?.reduce((n, s) => n + s.bytes, 0) ?? 0;
  const clear = async (s: Space) => {
    const k = KINDS[s.kind];
    if (k.lose && !(await askConfirm({ title: `Clear ${k.name.toLowerCase()}?`, text: `This frees ${size(s.bytes)}. ${k.lose}`, yes: "Clear", danger: true }))) return;
    setBusy(s.kind);
    try {
      const now = await api.storageClear(s.kind);
      setAll(now);
      toast(`Freed ${size(s.bytes - (now.find((x) => x.kind === s.kind)?.bytes ?? 0))}`);
      loadPrepared();
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="card">
      <div className="card-head">
        <h3>Storage</h3>
        <span className="muted">{all ? size(total) : "Counting…"}</span>
      </div>
      <div className="space-bar" aria-hidden="true">
        {all?.filter((s) => s.bytes > 0).map((s) => <i key={s.kind} style={{ flexGrow: s.bytes, background: KINDS[s.kind].colour }} />)}
      </div>
      {all?.map((s) => (
        <Row
          key={s.kind}
          title={
            <>
              <i className="space-dot" style={{ background: KINDS[s.kind].colour }} />
              {KINDS[s.kind].name}
            </>
          }
          sub={KINDS[s.kind].about}
        >
          <span className="muted tabular space-size">{s.bytes ? size(s.bytes) : "Empty"}</span>
          {KINDS[s.kind].lose != null && (
            <button className="btn" disabled={!s.bytes || busy != null} onClick={() => clear(s)}>
              {busy === s.kind ? "Clearing…" : "Clear"}
            </button>
          )}
        </Row>
      ))}
      <div className="muted" style={{ fontSize: 12.5 }}>
        Your songs stay where they are and aren't counted here.
      </div>
    </div>
  );
}

/** What this window keeps: favourites, plays and how things are shown. */
const kept = () => Object.fromEntries(Object.entries(localStorage).filter(([k]) => k.startsWith("palmsong.")));

const FILTERS = [{ name: "PalmSong backup", extensions: ["palmsong"] }];
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const listed = (c: BackupContents) => `${count(c.songs, "song")} and ${count(c.playlists, "playlist")}`;

function BackupCard() {
  const [busy, setBusy] = useState(false);
  const during = (work: () => Promise<void>) => async () => {
    setBusy(true);
    try {
      await work();
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setBusy(false);
    }
  };
  const make = during(async () => {
    const path = await save({ defaultPath: `PalmSong ${new Date().toLocaleDateString("sv")}.palmsong`, filters: FILTERS });
    if (path) toast(`Backed up ${listed(await api.backupMake(path, kept()))}`);
  });
  const restore = during(async () => {
    const path = await open({ multiple: false, filters: FILTERS });
    if (typeof path !== "string") return;
    const c = await api.backupLook(path);
    const away = c.songs - c.here;
    const ok = await askConfirm({
      title: "Use this backup?",
      text: `It has ${listed(c)}, and takes the place of the library, playlists and settings here. ${
        away ? `${count(away, "song")} in it can't be found on ${thisComputer}: add the folder they're in and they come back. ` : ""
      }PalmSong starts again afterwards.`,
      yes: "Use it",
      danger: true,
    });
    if (!ok) return;
    const page = await api.backupRestore(path, kept());
    Object.keys(kept()).forEach((k) => localStorage.removeItem(k));
    for (const [k, v] of Object.entries(page)) localStorage.setItem(k, v);
    await api.startAgain();
  });
  return (
    <div className="card">
      <div className="card-head">
        <h3>Backup</h3>
      </div>
      <Row title="Save a backup" sub="One file with your library and its details, playlists, favourites, plays, scores, lyrics and settings. Your songs aren't in it.">
        <button className="btn" disabled={busy} onClick={make}>
          Save…
        </button>
      </Row>
      <Row title="Use a backup" sub={`On ${thisComputer} or another one. What's here is kept first, in PalmSong's data folder.`}>
        <button className="btn" disabled={busy} onClick={restore}>
          Choose…
        </button>
      </Row>
    </div>
  );
}

function ReportCard() {
  const [r, setR] = useState<BugReport | null>(null);
  const load = useCallback(() => api.bugReport().then(setR, (e) => toast(String(e), "error")), []);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(r!.text);
      toast("Copied. Paste it into your bug report.");
    } catch (e) {
      toast(String(e), "error");
    }
  };
  return (
    <div className="card">
      <div className="card-head">
        <h3>Something went wrong?</h3>
      </div>
      <Row title="For a bug report" sub={`The version, your controller and what PalmSong wrote down lately. It stays on ${yourComputer} until you paste it somewhere.`}>
        {r ? (
          <button className="btn primary" onClick={copy}>
            Copy
          </button>
        ) : (
          <button className="btn" onClick={load}>
            Show it
          </button>
        )}
      </Row>
      {r && (
        <>
          <pre className="report" tabIndex={0}>
            {r.text}
          </pre>
          <div className="row" style={{ justifyContent: "space-between", gap: 12 }}>
            <span className="muted" style={{ fontSize: 12.5 }}>
              Names of songs can be in it. Have a look before you share it.
            </span>
            {r.folder && (
              <button className="btn ghost" onClick={() => api.revealFile(r.folder!).catch((e) => toast(String(e), "error"))}>
                Show the files
              </button>
            )}
          </div>
        </>
      )}
    </div>
  );
}
