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
import { tx } from "../i18n";
import { rich } from "../i18n/rich";
import { anySound, isMac } from "../lib/os";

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
      <span dir="auto" className="ellipsis">{props.name}</span>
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
            <div>{rich("Something is playing, but PalmSong only gets silence. macOS may not let it listen yet: turn on PalmSong under <b>System Audio Recording</b>.", { b: (s) => <b>{s}</b> })}
            </div>
            <button className="btn small primary" onClick={() => api.openListenPermission()}>{tx("Open System Settings")}</button>
          </>
        ) : (
          <div>{tx("Something is playing, but PalmSong only gets silence. Is it paused, or playing on another output?")}</div>
        )}
      </div>
    );
  if (l?.state === "failed") return <div className="listen-trouble">{tx("Can't listen: {message}. Trying again…", { message: l.message ?? tx("unknown problem") })}</div>;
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
      title={tx("Listening to")}
      summary={app ? (l.app ?? apps.find((a) => a.path === app)?.name) : tx("Any sound")}
      badge={
        <button className="btn small" onClick={() => api.listenStop()}>
          <IconStop />{" "}{tx("Stop")}</button>
      }
    >
      <div className="listen-choices" role="radiogroup" aria-label={tx("What to listen to")}>
        <Choice name={anySound} on={!app} onPick={() => startListening({ app: null })} />
        {gone && <Choice name={l.app ?? app} note={tx("not open")} on onPick={() => {}} />}
        {apps.map((a) => (
          <Choice key={a.path} name={a.name} note={a.playing ? "playing" : undefined} on={a.path === app} onPick={() => startListening({ app: a.path })} />
        ))}
      </div>
      {l.state !== "deaf" && l.state !== "failed" && <div className="listen-state faint">{listenText(l, other)}</div>}
      <Trouble />
      {songMode && <div className="listen-state faint">{tx("Song mode only works with library songs. Using Hybrid.")}</div>}
      {/* Holding the sound back needs muting apps, which only the Mac does so far. */}
      {isMac && (bluetooth || l.hold) && (
        <div className="listen-hold">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <span className="slider-label">{tx("Hold the sound back")}</span>
            <Toggle label={tx("Hold the sound back")} on={l.hold} onChange={(hold) => startListening({ hold })} />
          </div>
          <div className="faint">
            {l.hold
              ? tx("Sound and feel match. Video may look slightly ahead.")
              : tx("Delays sound to match Bluetooth vibration.")}
          </div>
        </div>
      )}
    </FoldCard>
  );
}
