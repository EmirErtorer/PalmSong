// Preparing songs for Song mode ahead of time: the Library's button, the
// strip that shows how far it is, and the mark on every song.
import { useMemo } from "react";
import { api } from "../lib/api";
import { prepareSongs, setState, useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { IconBolt, IconCheck } from "./Icons";
import { fromRust, percent, tx, txn } from "../i18n";
import { rich } from "../i18n/rich";
import { isMac } from "../lib/os";

/** How many of these songs are ready for Song mode. */
export function usePrepared(list: Track[]) {
  const prepared = useStore((s) => s.prepared);
  return useMemo(() => list.filter((t) => !t.error && prepared[t.path]).length, [list, prepared]);
}

export function PrepareButton({ list, filtered }: { list: Track[]; filtered: boolean }) {
  const prepared = useStore((s) => s.prepared);
  const active = useStore((s) => !!s.prepare?.active);
  const later = useStore((s) => s.prepareLater);
  const todo = useMemo(() => list.filter((t) => !prepared[t.path]), [list, prepared]);
  if (active || later || todo.length === 0) return null;
  return (
    <button
      className="btn"
      onClick={() => prepareSongs(todo.map((t) => t.id))}
      title={tx("Prepare for Song mode now, so there's no wait later")}
    >
      <IconBolt /> {todo.length < list.length ? txn(todo.length, "Prepare {n} more", "Prepare {n} more") : filtered ? tx("Prepare these") : tx("Prepare all")}
    </button>
  );
}

/** On a list's cover: how far preparing its songs has got while it runs,
 * and a mark once they're all ready. */
export function ListReady({ songs }: { songs: Track[] }) {
  const prepared = useStore((s) => s.prepared);
  const s = useStore((s) => s.prepare);
  const at = useStore((st) => (st.prepare?.running ? (st.songProgress[st.prepare.running]?.progress ?? 0) : 0));
  const playable = useMemo(() => songs.filter((t) => !t.error), [songs]);
  const ready = useMemo(() => playable.filter((t) => prepared[t.path]).length, [playable, prepared]);
  if (!playable.length) return null;
  const paths = new Set(playable.map((t) => t.path));
  const busy = !!s?.active && ((s.running != null && paths.has(s.running)) || s.waiting.some((p) => paths.has(p)));
  if (busy) {
    const running = s!.running != null && paths.has(s!.running) && !prepared[s!.running] ? at : 0;
    const value = (ready + running) / playable.length;
    return (
      <div className="list-ready busy" title={tx("Preparing: {ready} of {n} ready for Song mode", { ready, n: playable.length })}>
        <span className="list-ready-count tabular">
          {ready}/{playable.length}
        </span>
        <div className="progress">
          <div className="progress-fill" style={{ width: `${Math.min(100, value * 100)}%` }} />
        </div>
      </div>
    );
  }
  if (ready < playable.length) return null;
  return (
    <div className="list-ready done" title={tx("Every song is ready for Song mode")}>
      <IconCheck />
    </div>
  );
}

export function fmtLeft(secs: number) {
  const min = Math.max(1, Math.round(secs / 60));
  if (min < 60) return tx("about {min} min left", { min });
  const m = Math.round((min % 60) / 10) * 10;
  const h = Math.floor(min / 60) + (m === 60 ? 1 : 0);
  return m % 60 ? tx("about {h} h {m} min left", { h, m }) : tx("about {h} h left", { h });
}

function Strip({ value, children, buttons }: { value?: number; children: React.ReactNode; buttons: React.ReactNode }) {
  return (
    <div className="prepare-strip">
      <div className="row">
        <div style={{ minWidth: 0 }}>{children}</div>
        <div className="row" style={{ padding: 0, gap: 8, flex: "none" }}>
          {buttons}
        </div>
      </div>
      {value != null && (
        <div className="progress">
          <div className="progress-fill" style={{ width: `${Math.min(100, value * 100)}%` }} />
        </div>
      )}
    </div>
  );
}

export function PrepareStrip() {
  const s = useStore((s) => s.prepare);
  const later = useStore((s) => s.prepareLater);
  const model = useStore((s) => s.model);
  const library = useStore((s) => s.library);
  // A song that's ready and only gets its words counts whole.
  const at = useStore((s) => {
    const now = s.prepare?.running;
    return !now ? 0 : s.prepared[now] ? 1 : (s.songProgress[now]?.progress ?? 0);
  });
  const seconds = useMemo(() => {
    const m = new Map<string, number>();
    for (const t of library) m.set(t.path, (m.get(t.path) ?? 0) + (t.duration ?? 0));
    return m;
  }, [library]);

  if (later && !later.agreed) {
    return (
      <Strip
        buttons={
          <>
            <button className="btn" onClick={() => setState({ prepareLater: null })}>{tx("Not now")}</button>
            <button
              className="btn primary"
              onClick={() => {
                setState({ prepareLater: { ...later, agreed: true } });
                api.modelDownload();
              }}
            >{tx("Download and prepare")}</button>
          </>
        }
      >{isMac
        ? tx("Song mode needs a one-time download of {size} MB first. It runs on your Mac; nothing is uploaded.", { size: Math.round(model?.sizeMb ?? 166) })
        : tx("Song mode needs a one-time download of {size} MB first. It runs on your computer; nothing is uploaded.", { size: Math.round(model?.sizeMb ?? 166) })}</Strip>
    );
  }
  if (later) {
    return (
      <Strip
        value={model?.progress ?? 0}
        buttons={
          <button className="btn" onClick={() => setState({ prepareLater: null })} title={tx("Keeps downloading, but won't prepare songs")}>{tx("Don't prepare")}</button>
        }
      >{rich("Downloading what Song mode needs, <part>{done}</part>. Preparing starts after that.", { part: (s) => <span className="count">{s}</span> }, { done: percent(model?.progress ?? 0) })}</Strip>
    );
  }
  if (!s?.active) return null;

  // The running song may be one for the player that isn't on the list.
  const onList = s.total - s.done - s.waiting.length > 0 && s.running != null;
  const left = s.waiting.reduce((n, p) => n + (seconds.get(p) ?? 0), 0) + (onList ? (seconds.get(s.running!) ?? 0) * (1 - at) : 0);
  const time = s.pace ? fmtLeft(left * s.pace) : null;
  return (
    <Strip
      value={(s.done + (onList ? at : 0)) / s.total}
      buttons={
        <button className="btn" onClick={() => api.prepareStop()} title={tx("Finished songs are kept")}>{tx("Stop")}</button>
      }
    >
      <div className="count">{[
          s.paused ? (isMac ? tx("On hold until your Mac is charging") : tx("On hold until your computer is charging")) : tx("Preparing songs for Song mode"),
          tx("{done} of {total} done", { done: s.done, total: s.total }),
          !s.paused && time,
        ]
          .filter(Boolean)
          .join(" · ")}</div>
      <div className="faint" style={{ fontSize: 12 }}>{s.paused ? tx("The battery is below 30%. Stopping keeps finished songs.") : tx("You can keep listening. Stopping keeps finished songs.")}</div>
    </Strip>
  );
}

const R = 6;
const ROUND = 2 * Math.PI * R;

/** One song's state: ready, a live percentage, waiting, or what went wrong. */
export function PrepareMark({ path }: { path: string }) {
  const ready = useStore((s) => !!s.prepared[path]);
  const running = useStore((s) => s.prepare?.running === path);
  const waiting = useStore((s) => !!s.prepare?.active && s.prepare.waiting.includes(path));
  const progress = useStore((s) => s.songProgress[path]?.progress ?? 0);
  const error = useStore((s) => s.songError[path]);
  if (running && !ready) {
    return (
      <span className="prepare-mark now" title={tx("Preparing for Song mode: {done}", { done: percent(progress) })}>
        <svg viewBox="0 0 16 16" fill="none" strokeWidth="2">
          <circle className="ring-track" cx="8" cy="8" r={R} />
          <circle className="ring-fill" cx="8" cy="8" r={R} strokeDasharray={ROUND} strokeDashoffset={ROUND * (1 - progress)} transform="rotate(-90 8 8)" />
        </svg>
        {Math.round(progress * 100)}%
      </span>
    );
  }
  if (ready)
    return (
      <span className="prepare-mark ready" title={tx("Ready for Song mode")}>
        <IconCheck />
      </span>
    );
  if (waiting) return <span className="prepare-mark">{tx("Waiting")}</span>;
  if (error)
    return (
      <span className="prepare-mark failed" title={tx("Couldn't be prepared: {error}", { error: fromRust(error) })}>{tx("Failed")}</span>
    );
  return <span />;
}
