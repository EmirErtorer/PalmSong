import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState, type ComponentType } from "react";
import { api } from "./lib/api";
import { getState, openPicker, useStore } from "./lib/store";
import { DropTarget, NowPlayingBar, Toasts } from "./components/Chrome";
import { linkDot, linkName, linkText } from "./components/LinkStatus";
import { SongPicker } from "./components/SongPicker";
import { IconBattery, IconGame, IconLibrary, IconPulse, IconSliders, IconTarget, IconWave } from "./components/Icons";
import { CalibrateView } from "./views/CalibrateView";
import { DiagnosticsView } from "./views/DiagnosticsView";
import { FeelView } from "./views/FeelView";
import { GameView } from "./views/GameView";
import { LibraryView } from "./views/LibraryView";
import { SettingsView } from "./views/SettingsView";

type ViewId = "feel" | "library" | "game" | "calibrate" | "diagnostics" | "settings";

const VIEWS: { id: ViewId; label: string; icon: ComponentType; view: ComponentType }[] = [
  { id: "feel", label: "Feel", icon: IconWave, view: FeelView },
  { id: "library", label: "Library", icon: IconLibrary, view: LibraryView },
  { id: "game", label: "Play", icon: IconGame, view: GameView },
  { id: "calibrate", label: "Calibrate", icon: IconTarget, view: CalibrateView },
  { id: "diagnostics", label: "Diagnose", icon: IconPulse, view: DiagnosticsView },
  { id: "settings", label: "Settings", icon: IconSliders, view: SettingsView },
];

function NavDevice() {
  const d = useStore((s) => s.device);
  return (
    <div className="nav-device" title={d?.connected ? `${d.product ?? "Controller"} on ${linkName(d)}: ${linkText(d).toLowerCase()}` : "No controller"}>
      <span className={linkDot(d)} />
      {d?.connected && d.battery != null ? (
        <span className="row" style={{ gap: 3 }}>
          <IconBattery level={d.battery} style={{ width: 18, height: 18 }} />
          {d.battery}%
        </span>
      ) : (
        <span>No pad</span>
      )}
    </div>
  );
}

export function App() {
  const [view, setView] = useState<ViewId>("feel");
  const ready = useStore((s) => s.ready);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        openPicker(!getState().picker);
        return;
      }
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA") return;
      if (e.code === "Space" && view !== "game") {
        e.preventDefault();
        api.transport("toggle");
      }
      if (e.metaKey && e.key >= "1" && e.key <= "6") setView(VIEWS[Number(e.key) - 1].id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view]);

  // The menu-bar panel's "Choose a song" opens the picker here.
  useEffect(() => {
    const un = listen("open-picker", () => openPicker(true));
    return () => {
      un.then((f) => f());
    };
  }, []);

  // Each page starts at its top.
  const viewRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    viewRef.current?.scrollTo({ top: 0 });
  }, [view]);

  const Current = VIEWS.find((v) => v.id === view)!.view;
  return (
    <div className="app">
      <nav className="nav drag">
        <img className="nav-logo" src="/logo.svg" draggable={false} />
        {VIEWS.map((v) => (
          <button key={v.id} className={`nav-item ${view === v.id ? "active" : ""}`} onClick={() => setView(v.id)} style={{ WebkitAppRegion: "no-drag" } as never}>
            {view === v.id && <motion.div layoutId="nav-pill" className="nav-pill" transition={{ type: "spring", stiffness: 500, damping: 40 }} />}
            <v.icon />
            <span>{v.label}</span>
          </button>
        ))}
        <div className="nav-spacer" />
        <NavDevice />
      </nav>
      <main className="main">
        <div className="topbar drag" data-tauri-drag-region />
        <div className="view" ref={viewRef}>
          {ready && (
            <AnimatePresence mode="wait">
              <motion.div
                key={view}
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -6 }}
                transition={{ type: "spring", stiffness: 420, damping: 36, mass: 0.7 }}
                style={{ minHeight: "100%" }}
              >
                <div className="kicker">
                  {String(VIEWS.findIndex((v) => v.id === view) + 1).padStart(2, "0")} — {VIEWS.find((v) => v.id === view)!.label}
                </div>
                <Current />
              </motion.div>
            </AnimatePresence>
          )}
        </div>
      </main>
      <NowPlayingBar />
      <SongPicker />
      <DropTarget />
      <Toasts />
    </div>
  );
}
