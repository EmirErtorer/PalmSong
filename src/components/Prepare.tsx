// Preparing songs for Song mode ahead of time: the Library's button, the
// strip that shows how far it is, and the mark on every song.
import { useMemo } from "react";
import { api } from "../lib/api";
import { prepareSongs, setState, useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { IconBolt, IconCheck } from "./Icons";
import { yourComputer } from "../lib/os";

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
  const [songs, them] = todo.length === 1 ? ["this song", "it"] : [`these ${todo.length} songs`, "them"];
  return (
    <button
      className="btn"
      onClick={() => prepareSongs(todo.map((t) => t.id))}
      title={`Get ${songs} ready for Song mode now, so there's no wait when you play ${them}. Songs that are ready are skipped.`}
    >
      <IconBolt /> {todo.length < list.length ? `Prepare ${todo.length} more` : filtered ? "Prepare these" : "Prepare all"}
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
      <div className="list-ready busy" title={`Preparing: ${ready} of ${playable.length} ready for Song mode`}>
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
    <div className="list-ready done" title="Every song is ready for Song mode">
      <IconCheck />
    </div>
  );
}

export function fmtLeft(secs: number) {
  const min = Math.max(1, Math.round(secs / 60));
  if (min < 60) return `about ${min} min left`;
  const m = Math.round((min % 60) / 10) * 10;
  const h = Math.floor(min / 60) + (m === 60 ? 1 : 0);
  return `about ${h} h${m % 60 ? ` ${m} min` : ""} left`;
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
            <button className="btn" onClick={() => setState({ prepareLater: null })}>
              Not now
            </button>
            <button
              className="btn primary"
              onClick={() => {
                setState({ prepareLater: { ...later, agreed: true } });
                api.modelDownload();
              }}
            >
              Download and prepare
            </button>
          </>
        }
      >
        Song mode needs a one-time download of {Math.round(model?.sizeMb ?? 166)} MB first. It runs on {yourComputer}; nothing is uploaded.
      </Strip>
    );
  }
  if (later) {
    return (
      <Strip
        value={model?.progress ?? 0}
        buttons={
          <button className="btn" onClick={() => setState({ prepareLater: null })} title="The download goes on; songs won't be prepared after it">
            Don't prepare
          </button>
        }
      >
        Downloading what Song mode needs, <span className="count">{Math.round((model?.progress ?? 0) * 100)}%</span>. Preparing starts after that.
      </Strip>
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
        <button className="btn" onClick={() => api.prepareStop()} title="Songs that are ready stay ready. Press Prepare later to go on with the rest.">
          Stop
        </button>
      }
    >
      <div className="count">
        {s.paused ? `On hold until ${yourComputer} is charging` : "Preparing songs for Song mode"} · {s.done} of {s.total} done
        {!s.paused && time && ` · ${time}`}
      </div>
      <div className="faint" style={{ fontSize: 12 }}>
        {s.paused ? "The battery is below 30%. " : "You can keep playing music. "}Stop whenever you like: songs that are ready stay ready.
      </div>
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
      <span className="prepare-mark now" title={`Preparing for Song mode: ${Math.round(progress * 100)}%`}>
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
      <span className="prepare-mark ready" title="Ready for Song mode">
        <IconCheck />
      </span>
    );
  if (waiting) return <span className="prepare-mark">Waiting</span>;
  if (error)
    return (
      <span className="prepare-mark failed" title={`Couldn't be prepared: ${error}`}>
        Failed
      </span>
    );
  return <span />;
}
