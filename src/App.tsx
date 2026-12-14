import { listen } from "@tauri-apps/api/event";
import { TranslationWindow } from "./components/TranslationWindow";
import { ConfirmBox } from "./components/ConfirmBox";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, type ComponentType } from "react";
import { api } from "./lib/api";
import { getState, openPicker, setState, useStore, type ViewId } from "./lib/store";
import { DropTarget, NowPlayingBar, Toasts } from "./components/Chrome";
import { linkDot, linkName, linkText } from "./components/LinkStatus";
import { FlashWarning, Hud } from "./components/Overlays";
import { SongPicker } from "./components/SongPicker";
import { Welcome } from "./components/Welcome";
import { IconBattery, IconCup, IconGame, IconLibrary, IconLyrics, IconSliders, IconWave } from "./components/Icons";
import { LyricsView } from "./views/LyricsView";
import { FeelView } from "./views/FeelView";
import { GameView } from "./views/GameView";
import { LibraryView } from "./views/LibraryView";
import { SettingsView } from "./views/SettingsView";

const VIEWS: { id: ViewId; label: string; icon: ComponentType; view: ComponentType }[] = [
  { id: "feel", label: "Feel", icon: IconWave, view: FeelView },
  { id: "lyrics", label: "Lyrics", icon: IconLyrics, view: LyricsView },
  { id: "library", label: "Library", icon: IconLibrary, view: LibraryView },
  { id: "game", label: "Play", icon: IconGame, view: GameView },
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
        <span>No controller</span>
      )}
    </div>
  );
}

const setView = (view: ViewId) => setState({ view });

/** Space and Enter belong to what the keyboard is on. */
const onControl = (e: KeyboardEvent) => e.target instanceof HTMLElement && e.target !== document.body && e.target.matches(":focus-visible");

export function App() {
  const view = useStore((s) => s.view);
  const ready = useStore((s) => s.ready);
  const welcome = useStore((s) => s.settings?.welcomed === false);
  const covered = useStore((s) => s.playing) || welcome;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // The welcome, the question and a game have the window to themselves.
      if (getState().askFlash || getState().settings?.welcomed === false || getState().playing) return;
      if (e.metaKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        openPicker(!getState().picker);
        return;
      }
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA") return;
      if (e.code === "Space" && view !== "game" && !onControl(e)) {
        e.preventDefault();
        api.transport("toggle");
      }
      if (e.metaKey && e.key >= "1" && e.key <= "5") setView(VIEWS[Number(e.key) - 1].id);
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
      <nav className="nav drag" inert={covered}>
        <img className="nav-logo" src="/logo.svg" draggable={false} />
        {VIEWS.map((v) => (
          <button key={v.id} className={`nav-item ${view === v.id ? "active" : ""}`} aria-current={view === v.id ? "page" : undefined} onClick={() => setView(v.id)} style={{ WebkitAppRegion: "no-drag" } as never}>
            {view === v.id && <motion.div layoutId="nav-pill" className="nav-pill" transition={{ type: "spring", stiffness: 500, damping: 40 }} />}
            <v.icon />
            <span>{v.label}</span>
          </button>
        ))}
        <div className="nav-spacer" />
        <button className="nav-item nav-support" title="Support PalmSong on Buy Me a Coffee (opens your browser)" onClick={() => api.openSupport()} style={{ WebkitAppRegion: "no-drag" } as never}>
          <IconCup />
          <span>Support</span>
        </button>
        <NavDevice />
      </nav>
      <main className="main" inert={covered}>
        <div className="topbar drag" data-tauri-drag-region />
        <div className="view" ref={viewRef}>
          {ready && !welcome && (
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
      <NowPlayingBar inert={covered} />
      <SongPicker />
      <DropTarget />
      <Hud />
      <Welcome />
      <FlashWarning />
      <TranslationWindow />
      <ConfirmBox />
      <Toasts />
    </div>
  );
}
