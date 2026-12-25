// Playing along with other apps: what's being listened to, and the choices.
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { listenText, startListening } from "../lib/listen";
import { useStore } from "../lib/store";
import type { SoundApp } from "../lib/types";
import { Toggle } from "./Controls";
import { FoldCard } from "./FoldCard";
import { IconStop } from "./Icons";
import { onBluetooth } from "./LinkStatus";
import { isMac, thisComputer } from "../lib/os";

/** Apps with sound, looked up again while this is on screen. */
function useSoundApps(): SoundApp[] {
  const [apps, setApps] = useState<SoundApp[]>([]);
  useEffect(() => {
    let gone = false;
    const look = () => api.soundApps().then((a) => !gone && setApps(a ?? [])).catch(() => {});
    look();
    const t = setInterval(look, 1500);
    return () => {
      gone = true;
      clearInterval(t);
    };
  }, []);
  return apps;
}

function Choice(props: { name: string; note?: string; on: boolean; onPick: () => void }) {
  return (
    <button className={`listen-choice ${props.on ? "on" : ""}`} role="radio" aria-checked={props.on} onClick={props.onPick}>
      <span className="ellipsis">{props.name}</span>
      {props.note && <span className="faint listen-note">{props.note}</span>}
    </button>
  );
}

/** What to do when nothing gets through. */
function Trouble() {
  const l = useStore((s) => s.player?.listening);
  if (l?.state === "deaf")
    return (
      <div className="listen-trouble">
        {isMac ? (
          <>
            <div>
              Something is playing, but PalmSong only gets silence. macOS may not let it listen yet: turn on PalmSong under <b>System Audio Recording</b>.
            </div>
            <button className="btn small primary" onClick={() => api.openListenPermission()}>
              Open System Settings
            </button>
          </>
        ) : (
          <div>Something is playing, but PalmSong only gets silence. Is it paused, or playing on another output?</div>
        )}
      </div>
    );
  if (l?.state === "failed") return <div className="listen-trouble">Can't listen: {l.message ?? "unknown problem"}. Trying again…</div>;
  return null;
}

export function ListenCard() {
  const l = useStore((s) => s.player?.listening);
  const other = useStore((s) => s.other);
  const choice = useStore((s) => s.settings?.listen);
  const bluetooth = useStore((s) => onBluetooth(s.device));
  const songMode = useStore((s) => s.settings?.params.mode === "song");
  const apps = useSoundApps();
  if (!l) return null;
  const app = choice?.app ?? null;
  const gone = app && !apps.some((a) => a.path === app);
  return (
    <FoldCard
      id="listen"
      title="Listening to"
      summary={app ? (l.app ?? apps.find((a) => a.path === app)?.name) : "Any sound"}
      badge={
        <button className="btn small" onClick={() => api.listenStop()}>
          <IconStop /> Stop
        </button>
      }
    >
      <div className="listen-choices" role="radiogroup" aria-label="What to listen to">
        <Choice name={`Any sound on ${thisComputer}`} on={!app} onPick={() => startListening({ app: null })} />
        {gone && <Choice name={l.app ?? app} note="not open" on onPick={() => {}} />}
        {apps.map((a) => (
          <Choice key={a.path} name={a.name} note={a.playing ? "playing" : undefined} on={a.path === app} onPick={() => startListening({ app: a.path })} />
        ))}
      </div>
      {l.state !== "deaf" && l.state !== "failed" && <div className="listen-state faint">{listenText(l, other)}</div>}
      <Trouble />
      {songMode && <div className="listen-state faint">Song mode only works with library songs. Using Hybrid.</div>}
      {/* Holding the sound back needs muting apps, which only the Mac does so far. */}
      {isMac && (bluetooth || l.hold) && (
        <div className="listen-hold">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">Hold the sound back</span>
            <Toggle label="Hold the sound back" on={l.hold} onChange={(hold) => startListening({ hold })} />
          </div>
          <div className="faint">
            {l.hold
              ? "Sound and feel match. Video may look slightly ahead."
              : "Delays sound to match Bluetooth vibration."}
          </div>
        </div>
      )}
    </FoldCard>
  );
}
