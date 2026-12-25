// The stage: the live controller, or the music as a Score or a Glow, and the switch between them.
// Shared by the Feel page and the menu-bar panel.
import { useEffect, useState, type ReactNode } from "react";
import { setState, useStore } from "../lib/store";
import { Controller3D } from "./Controller3D";
import { GlowScene, MusicLegend } from "./music/GlowScene";
import { ScoreScene } from "./music/ScoreScene";
import { usePicture } from "./music/usePicture";
import { SoundCaption } from "./SoundCaption";
import { tx } from "../i18n";

type StageView = "controller" | "score" | "glow";
const STAGE_KEY = "palmsong.stageView";

function stored(): StageView | null {
  const v = localStorage.getItem(STAGE_KEY);
  if (v === "music") return "score";
  return v === "controller" || v === "score" || v === "glow" ? v : null;
}

/** What the stage shows. Until someone picks, it follows whether a
 * controller is connected. A pick in one window shows in the other. */
function useStageView(): [StageView, (v: StageView) => void] {
  const connected = useStore((s) => !!s.device?.connected);
  const [picked, setPicked] = useState<StageView | null>(stored);
  useEffect(() => {
    const other = (e: StorageEvent) =>
      e.key === STAGE_KEY && setPicked(stored());
    const here = () => setPicked(stored());
    window.addEventListener("storage", other);
    window.addEventListener(STAGE_KEY, here);
    return () => {
      window.removeEventListener("storage", other);
      window.removeEventListener(STAGE_KEY, here);
    };
  }, []);
  return [picked ?? (connected ? "controller" : "score"), pickStageView];
}

/** Shows `v` on every stage, in this window and the others. */
function pickStageView(v: StageView) {
  localStorage.setItem(STAGE_KEY, v);
  window.dispatchEvent(new Event(STAGE_KEY));
}

/** The caption of the moment, beside the song's title in the player bar. On Feel the stage has it. */
export function BarCaption() {
  const picture = usePicture();
  const onFeel = useStore((s) => s.view === "feel");
  return onFeel ? null : <SoundCaption picture={picture} variant="bar" />;
}

/** The song's Score, small, in the player bar: a click opens it on Feel. */
export function MiniScore() {
  const picture = usePicture();
  const onFeel = useStore((s) => s.view === "feel");
  if (!picture || onFeel) return null;
  return (
    <button
      className="mini-score"
      title={tx("The song's Score: open it on Feel")}
      aria-label={tx("Open the song's Score")}
      onClick={(e) => {
        e.stopPropagation();
        pickStageView("score");
        setState({ view: "feel" });
      }}
    >
      <ScoreScene picture={picture} mini />
    </button>
  );
}

/** `head`: what sits in the stage's top row (the link readouts on Feel).
 * `children` get whether the music is shown instead of the controller. */
export function Stage({
  songMode,
  head,
  children,
}: {
  songMode: boolean;
  head?: ReactNode;
  children?: (music: boolean) => ReactNode;
}) {
  const [view, setView] = useStageView();
  const live = useStore((s) => !!s.player?.listening);
  const hasTrack = useStore((s) => !!s.player?.track);
  const picture = usePicture();
  const music = view !== "controller";
  return (
    <div className={`stage-controller ${music ? "stage-music" : ""}`}>
      {music ? (
        <>
          {view === "score" && !live ? (
            <ScoreScene picture={picture} />
          ) : (
            <GlowScene picture={live ? null : picture} />
          )}
          {head && <div className="controller-3d-tools">{head}</div>}
          {(view === "glow" || live) && (hasTrack || live) && (
            <MusicLegend song={songMode} />
          )}
        </>
      ) : (
        <Controller3D head={head} />
      )}
      {!live && <SoundCaption picture={picture} variant="over" />}
      <div
        className="stage-view-switch"
        role="group"
        aria-label={tx("What the stage shows")}
      >
        <button
          className={!music ? "on" : ""}
          aria-pressed={!music}
          onClick={() => setView("controller")}
          title={tx("Show the controller and what each hand feels")}
        >{tx("Controller")}</button>
        <button
          className={view === "score" ? "on" : ""}
          aria-pressed={view === "score"}
          onClick={() => setView("score")}
          title={tx("The song's notes, drums and bass scrolling past a line, so you see what's coming")}
        >{tx("Score")}</button>
        <button
          className={view === "glow" ? "on" : ""}
          aria-pressed={view === "glow"}
          onClick={() => setView("glow")}
          title={tx("Calm lights that move with the song")}
        >{tx("Glow")}</button>
      </div>
      {children?.(music)}
    </div>
  );
}
