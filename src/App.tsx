import { listen } from "@tauri-apps/api/event";
import { TranslationWindow } from "./components/TranslationWindow";
import { UpdateWindow } from "./components/UpdateWindow";
import { ConfirmBox } from "./components/ConfirmBox";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, type ComponentType } from "react";
import { api } from "./lib/api";
import { getState, openPicker, setState, updateSettings, useStore, type ViewId } from "./lib/store";
import { DropTarget, NowPlayingBar, Toasts } from "./components/Chrome";
import { linkDot, linkName, linkText } from "./components/LinkStatus";
import { DownloadsWindow } from "./components/Downloads";
import { FlashWarning, Hud } from "./components/Overlays";
import { Logo } from "./components/Logo";
import { SongPicker } from "./components/SongPicker";
import { Welcome } from "./components/Welcome";
import { IconBattery, IconController, IconCup, IconDownload, IconGame, IconLibrary, IconList, IconLyrics, IconSliders, IconWave } from "./components/Icons";
import { ControllerView } from "./views/ControllerView";
import { PlaylistsView } from "./views/PlaylistsView";
import { DuplicatesHost } from "./components/Duplicates";
import { ShareCardHost } from "./components/ShareCard";
import { EditDetailsHost } from "./components/EditDetails";
import { SongMenuHost } from "./components/SongMenu";
import { QueuePanel } from "./components/QueuePanel";
import { followController } from "./lib/looks";
import { followPad } from "./lib/pad";
import { startPlayCounting } from "./lib/music";
import { answerSupport, startAsking } from "./lib/support";
import { SupportCard } from "./components/SupportCard";
import { newerVersion, startLookingForUpdates } from "./lib/updates";
import { LyricsView } from "./views/LyricsView";
import { FeelView } from "./views/FeelView";
import { GameView } from "./views/GameView";
import { LibraryView } from "./views/LibraryView";
import { SettingsView } from "./views/SettingsView";
import { lower, tx, txc } from "./i18n";

const VIEWS: { id: ViewId; label: string; icon: ComponentType; view: ComponentType }[] = [
  { id: "feel", label: tx("Feel"), icon: IconWave, view: FeelView },
  { id: "lyrics", label: tx("Lyrics"), icon: IconLyrics, view: LyricsView },
  { id: "library", label: tx("Library"), icon: IconLibrary, view: LibraryView },
  { id: "playlists", label: tx("Playlists"), icon: IconList, view: PlaylistsView },
  { id: "game", label: txc("page: play along with a song as a game", "Play"), icon: IconGame, view: GameView },
  { id: "controller", label: tx("Controller"), icon: IconController, view: ControllerView },
  { id: "settings", label: tx("Settings"), icon: IconSliders, view: SettingsView },
];

function NavDevice() {
  const d = useStore((s) => s.device);
  return (
    <div className="nav-device" title={d?.connected ? tx("{controller} on {link}: {state}", { controller: d.product ?? tx("Controller"), link: linkName(d), state: lower(linkText(d)) }) : tx("No controller")}>
      <span className={linkDot(d)} />
      {d?.connected && d.battery != null ? (
        <span className="row" style={{ gap: 3 }}>
          <IconBattery level={d.battery} style={{ width: 18, height: 18 }} />
          {d.battery}%
        </span>
      ) : (
        <span>{tx("No controller")}</span>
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
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        openPicker(!getState().picker);
        return;
      }
      const mod = e.metaKey || e.ctrlKey;
      // ⌘F: the library's search.
      if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        if (getState().view !== "library") setState({ view: "library", libraryAt: { tab: "songs" } });
        setTimeout(() => (document.getElementById("library-search") as HTMLInputElement | null)?.focus(), 60);
        return;
      }
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (e.code === "Space" && view !== "game" && !onControl(e)) {
        e.preventDefault();
        api.transport("toggle");
      }
      // ⌘← ⌘→: previous and next song. ⌘↑ ⌘↓: volume.
      if (mod && e.key === "ArrowRight") (e.preventDefault(), api.transport("next"));
      if (mod && e.key === "ArrowLeft") (e.preventDefault(), api.transport("prev"));
      if (mod && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
        e.preventDefault();
        const by = e.key === "ArrowUp" ? 0.1 : -0.1;
        updateSettings((s) => ({ ...s, volume: Math.round(Math.max(0, Math.min(1, s.volume + by)) * 100) / 100 }));
      }
      // ⌘L: the queue.
      if (mod && e.key.toLowerCase() === "l") (e.preventDefault(), setState({ queueOpen: !getState().queueOpen }));
      if (mod && e.key >= "1" && e.key <= String(VIEWS.length)) setView(VIEWS[Number(e.key) - 1].id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view]);

  // Plays are counted for Recently played and Most played.
  useEffect(() => startPlayCounting(), []);
  // Each controller has the look it was last used with.
  useEffect(() => followController(), []);
  useEffect(() => followPad(), []);

  useEffect(() => (ready ? startAsking() : undefined), [ready]);
  const supporting = useStore((s) => !!s.support);

  // A newer version shows above Support.
  const newer = useStore(newerVersion);
  const updateReady = useStore((s) => s.update?.step.at === "ready");
  const got = useStore((s) => (s.update?.step.at === "getting" ? `${Math.floor((100 * s.update.step.got) / (s.update.step.total || 1))}%` : null));
  useEffect(() => (ready ? startLookingForUpdates() : undefined), [ready]);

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
        <div className="nav-logo">
          <Logo />
        </div>
        {VIEWS.map((v) => (
          <button key={v.id} className={`nav-item ${view === v.id ? "active" : ""}`} aria-current={view === v.id ? "page" : undefined} onClick={() => setView(v.id)} style={{ WebkitAppRegion: "no-drag" } as never}>
            {view === v.id && <motion.div layoutId="nav-pill" className="nav-pill" transition={{ type: "spring", stiffness: 500, damping: 40 }} />}
            <v.icon />
            <span>{v.label}</span>
          </button>
        ))}
        <div className="nav-spacer" />
        {newer && (
          <button className="nav-item nav-support nav-update" title={updateReady ? tx("PalmSong {version} is downloaded: restart to use it", { version: newer.version }) : tx("PalmSong {version} is out: see what's in it", { version: newer.version })} onClick={() => setState({ updateOpen: true })} style={{ WebkitAppRegion: "no-drag" } as never}>
            <IconDownload />
            <span className="tabular">{updateReady ? tx("Restart") : got ?? tx("Update")}</span>
          </button>
        )}
        <button className="nav-item nav-support" title={tx("Support PalmSong with a coffee or a star")} aria-expanded={supporting} onClick={() => (supporting ? answerSupport(false) : setState({ support: "button" }))} style={{ WebkitAppRegion: "no-drag" } as never}>
          <IconCup />
          <span>{tx("Support")}</span>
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
                data-page={view}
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
      <QueuePanel />
      <SongMenuHost />
      <EditDetailsHost />
      <DuplicatesHost />
      <ShareCardHost />
      <DropTarget />
      <Hud />
      <Welcome />
      <FlashWarning />
      <DownloadsWindow />
      <TranslationWindow />
      <UpdateWindow />
      <ConfirmBox />
      <SupportCard />
      <Toasts />
    </div>
  );
}
