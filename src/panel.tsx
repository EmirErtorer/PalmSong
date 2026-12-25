// The menu-bar panel: what plays, transport, the stage and the link.
import { emit } from "@tauri-apps/api/event";
import { api } from "./lib/api";
import { connect, useStore } from "./lib/store";
import { IconBattery, IconBluetooth, IconLibrary, IconListen, IconUsb } from "./components/Icons";
import { linkDot, linkName, linkText, onBluetooth } from "./components/LinkStatus";
import { NowCover, TimeLine, TransportButtons } from "./components/Chrome";
import { feltMode, listenLine, listenTitle, startListening } from "./lib/listen";
import { LRMeter } from "./components/Visualizer";
import { Stage } from "./components/Stage";
import { NowLyricLine } from "./components/lyrics/NowLyricLine";
import { restUntilOpened } from "./lib/frames";
import { start } from "./start";
import { tx } from "./i18n";
import { os } from "./lib/os";

function Panel() {
  const ready = useStore((s) => s.ready);
  const player = useStore((s) => s.player);
  const other = useStore((s) => s.other);
  const device = useStore((s) => s.device);
  const settings = useStore((s) => s.settings);
  const canListen = useStore((s) => s.canListen);
  const mode = useStore(feltMode);
  if (!ready || !settings) return <div className="panel-root" />;
  const t = player?.track;
  const live = player?.listening;
  return (
    <div className="panel-root">
      <div className="panel-now">
        <NowCover />
        <div style={{ minWidth: 0, flex: 1 }}>
          <div className="faint" style={{ fontSize: 10.5, textTransform: "uppercase", letterSpacing: "0.08em", fontWeight: 600 }}>{tx("Now feeling")}</div>
          <div dir="auto" className="np-title">{live ? listenTitle(live, other) : (t?.title ?? tx("Nothing playing"))}</div>
          <div dir="auto" className="np-artist">{live ? listenLine(live, other) : t ? <NowLyricLine always fallback={t.artist ?? tx("Unknown artist")} /> : " "}</div>
        </div>
        <LRMeter width={56} height={22} />
      </div>
      <div className="row transport" style={{ justifyContent: "center", gap: 6 }}>
        <button
          className="icon-btn"
          title={tx("Choose a song")}
          onClick={async () => {
            await api.openMain();
            emit("open-picker");
          }}
        >
          <IconLibrary />
        </button>
        <TransportButtons />
        {canListen && (
          <button
            className={`icon-btn ${live ? "live" : ""}`}
            title={live ? tx("Stop listening") : tx("Feel what other apps play")}
            onClick={() => (live ? api.listenStop() : startListening())}
          >
            <IconListen />
          </button>
        )}
      </div>
      <TimeLine />
      <div className="panel-controller">
        <Stage songMode={mode === "song"} />
      </div>
      <div className="panel-foot">
        <div className="row" style={{ gap: 6, color: "var(--text-2)", fontSize: 12 }}>
          <span className={linkDot(device)} title={linkText(device)} />
          {device?.connected ? (
            <>
              {onBluetooth(device) ? <IconBluetooth style={{ width: 14, height: 14 }} /> : <IconUsb style={{ width: 14, height: 14 }} />}
              {linkName(device)}
              <IconBattery level={device.battery ?? 0} style={{ width: 18, height: 18, marginInlineStart: 6 }} />
              {device.battery ?? "–"}%
            </>
          ) : (
            tx("No controller")
          )}
        </div>
        <button className="btn small" onClick={() => api.openMain()}>{tx("Open app")}</button>
      </div>
    </div>
  );
}

if (os === "windows") restUntilOpened();
start(<Panel />).then(connect);
