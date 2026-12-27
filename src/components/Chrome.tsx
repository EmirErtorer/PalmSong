// App chrome: now-playing bar, drop overlay, toasts.
import { dropCover } from "./EditDetails";
import { isPicture, isSticker, stickerDrop } from "./PlaylistCover";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { AnimatePresence, motion } from "motion/react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { AUDIO_EXTENSIONS, api, fmtTime } from "../lib/api";
import { listenLine, listenTitle, startListening } from "../lib/listen";
import { livePosition, openPicker, setState, songPlaying, toast, updateSettings, useStore } from "../lib/store";
import { Cover, clickable, useDismiss } from "./Controls";
import { useFrame } from "../lib/frames";
import { IconHeart, IconLibrary, IconListen, IconMoon, IconMore, IconNext, IconPause, IconPlay, IconPrev, IconQueue, IconRepeat, IconShuffle, IconSpeaker, IconStop } from "./Icons";
import { isFav, setFav, useMusic } from "../lib/music";
import { openSongMenu } from "./SongMenu";
import { setSleep, useSleep } from "../lib/sleep";
import { LRMeter } from "./Visualizer";
import { NowLyricLine } from "./lyrics/NowLyricLine";
import { BarCaption, MiniScore } from "./Stage";
import { fromRust, percent, rtl, tx, txn } from "../i18n";
import { isMac, os, shortcut } from "../lib/os";

function seekTo(t: number) {
  api.seek(t);
  // Show the new position right away instead of waiting for status.
  setState((st) => ({
    player: st.player && !st.other ? { ...st.player, position: t } : st.player,
    other: st.other && { ...st.other, position: t },
    statusAt: performance.now(),
  }));
}

/** Steps with the keys or the controller become one jump, this long after the last one (ms). It's
 *  longer than the controller waits before it repeats a held button (remote.rs). */
const STEPS_END = 450;
/** A position told by the player this long after a jump (ms) may still be from before it. */
const SETTLE = 500;

function SeekBar() {
  const player = useStore((s) => s.player);
  const other = useStore((s) => s.other);
  const fill = useRef<HTMLDivElement>(null);
  const cur = useRef<HTMLSpanElement>(null);
  const shown = useRef("");
  const track = useRef<HTMLDivElement>(null);
  const [hover, setHover] = useState<number | null>(null);
  // While dragging or stepping, only the bar moves: the song jumps once, at the end.
  const drag = useRef<number | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const path = other?.title ?? player?.track?.path;
  useEffect(() => {
    // Another song: what was being chosen belonged to the last one.
    drag.current = null;
    return () => clearTimeout(timer.current);
  }, [path]);
  const jump = (t: number) => {
    clearTimeout(timer.current);
    drag.current = t;
    seekTo(t);
    timer.current = window.setTimeout(() => (drag.current = null), SETTLE);
  };
  const stepping = useRef(false);
  const held = useRef(false);
  const finishSteps = () => {
    if (!stepping.current || drag.current == null) return;
    stepping.current = false;
    jump(drag.current);
  };
  const duration = (other ?? player)?.duration ?? 0;
  const has = !!other || !!player?.track;
  const canSeek = other ? other.canSeek : has;
  useFrame(() => {
    const p = drag.current ?? livePosition();
    // Only what has changed is written: each write makes the page draw again.
    const width = `${duration > 0 ? Math.round((p / duration) * 2000) / 20 : 0}%`;
    const time = fmtTime(has ? p : null);
    if (fill.current && shown.current !== width) fill.current.style.width = shown.current = width;
    if (cur.current && cur.current.textContent !== time) cur.current.textContent = time;
  });
  const at = (x: number) => {
    const r = track.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (x - r.left) / r.width)) * duration;
  };
  return (
    <div className="seekbar tabular">
      <span ref={cur} style={{ textAlign: "right" }} />
      <div
        className={`seek-track ${drag.current != null ? "dragging" : ""}`}
        style={canSeek ? undefined : { cursor: "default" }}
        role="slider"
        aria-label={tx("Position")}
        aria-valuemin={0}
        aria-valuemax={Math.round(duration)}
        aria-valuenow={Math.round(livePosition())}
        aria-valuetext={fmtTime(livePosition())}
        tabIndex={canSeek ? 0 : -1}
        onKeyDown={(e) => {
          const d = { ArrowLeft: -5, ArrowDown: -5, ArrowRight: 5, ArrowUp: 5 }[e.key];
          if (!d || !canSeek) return;
          e.preventDefault();
          stepping.current = true;
          drag.current = Math.min(duration, Math.max(0, (drag.current ?? livePosition()) + d));
          clearTimeout(timer.current);
          timer.current = window.setTimeout(finishSteps, STEPS_END);
        }}
        onKeyUp={finishSteps}
        ref={track}
        onPointerDown={(e) => {
          if (!canSeek) return;
          clearTimeout(timer.current);
          stepping.current = false;
          held.current = true;
          drag.current = at(e.clientX);
          // Keep receiving moves outside the bar while dragging (best effort).
          try {
            e.currentTarget.setPointerCapture(e.pointerId);
          } catch {
            /* no capture: the drag still works while over the bar */
          }
        }}
        onPointerMove={(e) => {
          const t = at(e.clientX);
          setHover(t);
          if (held.current) drag.current = t;
        }}
        onPointerUp={(e) => {
          if (!held.current) return;
          held.current = false;
          jump(at(e.clientX));
        }}
        onPointerCancel={() => {
          held.current = false;
          drag.current = null;
        }}
        onPointerLeave={() => setHover(null)}
        title={hover != null ? fmtTime(hover) : undefined}
      >
        <div className="seek-rail">
          <div className="seek-fill" ref={fill} />
        </div>
      </div>
      <span>{fmtTime(has ? duration : null)}</span>
    </div>
  );
}

/** The cover of what's playing here or in another app. */
export function NowCover() {
  const live = useStore((s) => !!s.player?.listening);
  const path = useStore((s) => (s.player?.listening ? s.other?.cover : s.player?.track?.cover));
  if (live && !path)
    return (
      <div className="cover listen-cover">
        <IconListen />
      </div>
    );
  return <Cover path={path} />;
}

function ShuffleButton() {
  const on = useStore((s) => !!s.settings?.shuffle);
  return (
    <button
      className={`icon-btn switch ${on ? "on" : ""}`}
      aria-pressed={on}
      title={on ? tx("Shuffle is on: click to play in order") : tx("Shuffle: artists and albums spread out, favourites a little sooner")}
      onClick={() => updateSettings((s) => ({ ...s, shuffle: !s.shuffle }))}
    >
      <IconShuffle />
    </button>
  );
}

const REPEAT = { off: [tx("Repeat"), "all"], all: [tx("Repeating all songs"), "one"], one: [tx("Repeating this song"), "off"] } as const;

function RepeatButton() {
  const now = useStore((s) => s.settings?.repeat ?? "off");
  const [title, next] = REPEAT[now];
  return (
    <button className={`icon-btn switch ${now === "off" ? "" : "on"}`} aria-pressed={now !== "off"} title={title} onClick={() => updateSettings((s) => ({ ...s, repeat: next }))}>
      <IconRepeat one={now === "one"} />
    </button>
  );
}

/** Previous, play or pause, next, for the song here or in another app. Only
 * Stop if the other app doesn't say what it plays. */
export function TransportButtons() {
  const live = useStore((s) => !!s.player?.listening);
  const other = useStore((s) => s.other);
  const playing = useStore((s) => (s.other ? s.other.playing : songPlaying(s.player)));
  const app = other?.app;
  const named = (alone: string, there: string) => (app ? there : alone);
  if (live && !other)
    return (
      <button className="play-btn" onClick={() => api.listenStop()} title={tx("Stop listening (Space)")}>
        <IconStop />
      </button>
    );
  return (
    <>
      {!live && <ShuffleButton />}
      <button className="icon-btn" onClick={() => api.transport("prev")} disabled={other?.canPrev === false} title={named(tx("Previous"), tx("Previous in {app}", { app }))}>
        <IconPrev />
      </button>
      <button className="play-btn" onClick={() => api.transport("toggle")} title={playing ? named(tx("Pause (Space)"), tx("Pause in {app} (Space)", { app })) : named(tx("Play (Space)"), tx("Play in {app} (Space)", { app }))}>
        {playing ? <IconPause /> : <IconPlay />}
      </button>
      <button className="icon-btn" onClick={() => api.transport("next")} disabled={other?.canNext === false} title={named(tx("Next"), tx("Next in {app}", { app }))}>
        <IconNext />
      </button>
      {!live && <RepeatButton />}
    </>
  );
}

/** The seek bar, if what's playing has an end. */
export function TimeLine() {
  const live = useStore((s) => !!s.player?.listening);
  const seekable = useStore((s) => !!s.other?.duration);
  const track = useStore((s) => s.player?.track);
  if (!live || seekable) return <SeekBar />;
  return <div className="live-line faint ellipsis">{track ? tx("Live · {title} is paused", { title: track.title }) : tx("Live")}</div>;
}

export function NowPlayingBar({ inert }: { inert?: boolean }) {
  const player = useStore((s) => s.player);
  const settings = useStore((s) => s.settings);
  const songProgress = useStore((s) => s.songProgress);
  const t = player?.track;
  const live = player?.listening;
  const other = useStore((s) => s.other);
  const canListen = useStore((s) => s.canListen);
  const building = t ? (songProgress[t.path] ?? (player?.song_building ? { stage: "start", progress: 0 } : undefined)) : undefined;
  const songMode = settings?.params.mode === "song";
  const queueOpen = useStore((s) => s.queueOpen);
  return (
    <div className="npbar" inert={inert}>
      <div
        className="np-track clickable"
        {...clickable(() => openPicker(true))}
        onContextMenu={(e) => t && !live && openSongMenu(e, [t], { kind: "playing" })}
        title={tx("Choose a song ({shortcut})", { shortcut: shortcut("K") })}
      >
        <NowCover />
        <div style={{ minWidth: 0 }}>
          <div className="np-title-row">
            <div dir="auto" className="np-title">{live ? listenTitle(live, other) : t ? t.title : tx("Nothing playing")}</div>
            {t && !live && <BarCaption />}
          </div>
          <div dir="auto" className="np-artist">
            {live
              ? listenLine(live, other)
              : t
              ? songMode && building && (!player?.song || player.waiting_for_song)
                ? `${player?.song ? tx("Getting its lyrics") : tx("Preparing Song mode")} · ${percent(building.progress)}`
                : <NowLyricLine fallback={t.artist ?? tx("Unknown artist")} />
              : tx("Click to choose a song")}
          </div>
        </div>
        {!live && <MiniScore />}
      </div>
      <div className="np-center">
        <div className="transport">
          <button className="icon-btn" onClick={() => openPicker(true)} title={tx("Songs ({shortcut})", { shortcut: shortcut("K") })}>
            <IconLibrary />
          </button>
          <TransportButtons />
        </div>
        <TimeLine />
      </div>
      <div className="np-right">
        {t && !live && <NowHeart id={t.id} />}
        {t && !live && (
          <button
            className="icon-btn"
            title={tx("More")}
            aria-haspopup="menu"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              openSongMenu({ clientX: rtl ? r.right : r.left, clientY: r.top - 4 }, [t], { kind: "playing" });
            }}
          >
            <IconMore />
          </button>
        )}
        <SleepButton />
        <button className={`icon-btn queue-toggle ${queueOpen ? "on-soft" : ""}`} aria-pressed={queueOpen} onClick={() => setState({ queueOpen: !queueOpen })} title={tx("Queue: what's next, and what played")}>
          <IconQueue />
        </button>
        {canListen && (
          <button
            className={`listen-pill ${live ? "on" : ""}`}
            onClick={() => (live ? api.listenStop() : startListening())}
            title={live ? tx("Stop feeling other apps' sound") : isMac ? tx("Feel any sound from this Mac") : tx("Feel any sound from this computer")}
          >
            <IconListen />
            <span>{live ? tx("Listening") : tx("Any sound")}</span>
          </button>
        )}
        <div className="lr-meter" title={tx("Vibration level, left and right")}>
          <LRMeter />
        </div>
        <IconSpeaker style={{ width: 16, height: 16, color: "var(--text-3)" }} />
        <input
          type="range"
          min={0}
          max={1}
          step={0.01}
          value={settings?.volume ?? 1}
          onChange={(e) => {
            const v = Number(e.target.value);
            updateSettings((s) => ({ ...s, volume: v }));
          }}
          disabled={!!live && !live.hold}
          style={{ width: 90, accentColor: "var(--accent)", "--at": settings?.volume ?? 1 } as CSSProperties}
          title={live && !live.hold ? tx("The app you're listening to sets its own volume") : tx("Music volume (haptics are set separately)")}
        />
      </div>
    </div>
  );
}

/** The heart for the song playing. */
function NowHeart({ id }: { id: string }) {
  useMusic();
  const on = isFav(id);
  return (
    <button className={`icon-btn heart ${on ? "on" : ""}`} aria-pressed={on} onClick={() => setFav([id], !on)} title={on ? tx("Remove from Favourites") : tx("Add to Favourites")}>
      <IconHeart filled={on} />
    </button>
  );
}

/** Stop the music later: after some minutes or at the end of this song. */
function SleepButton() {
  const s = useSleep();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useDismiss(open, () => setOpen(false), [ref]);
  const pick = (v: number | "song" | null) => {
    setSleep(v);
    setOpen(false);
  };
  return (
    <div className="menu-wrap" ref={ref}>
      <button
        className={`icon-btn sleep-btn ${s.on ? "on-soft" : ""}`}
        onClick={() => setOpen(!open)}
        title={s.on ? (s.song ? tx("Sleep timer: stops at the end of this song") : tx("Sleep timer: stops in {n} min", { n: s.left })) : tx("Sleep timer")}
        aria-expanded={open}
      >
        <IconMoon />
        {s.on && <span className="sleep-left">{s.song ? "end" : `${s.left}m`}</span>}
      </button>
      {open && (
        <div className="menu right up">
          <div className="menu-label">{tx("Stop the music")}</div>
          {[15, 30, 45, 60, 90].map((m) => (
            <button key={m} onClick={() => pick(m)}>{txn(m, "In {n} minute", "In {n} minutes")}</button>
          ))}
          <button onClick={() => pick("song")}>{tx("At the end of this song")}</button>
          {s.on && (
            <button className="danger" onClick={() => pick(null)}>{tx("Turn the timer off")}</button>
          )}
        </div>
      )}
    </div>
  );
}

/** Full-window drag-and-drop target for files and folders. */
export function DropTarget() {
  const [over, setOver] = useState(false);
  useEffect(() => {
    // One picture is meant for an album: the one under it lights up.
    let picture = false;
    let stickers = false;
    let lit: Element | null = null;
    const light = (el: Element | null) => {
      if (el === lit) return;
      lit?.classList.remove("cover-drop");
      el?.classList.add("cover-drop");
      lit = el;
    };
    const inPage = (at: { x: number; y: number }) => {
      // Called physical everywhere, but only Windows counts in pixels.
      const k = os === "windows" ? window.devicePixelRatio || 1 : 1;
      return { clientX: at.x / k, clientY: at.y / k };
    };
    const under = (at: { x: number; y: number }, what: string) => {
      const { clientX, clientY } = inPage(at);
      return document.elementFromPoint(clientX, clientY)?.closest(what) ?? null;
    };
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter") {
        // On the Controller page pictures are stickers.
        stickers = !!stickerDrop.take && p.paths.length > 0 && p.paths.every(isSticker);
        picture = stickers || (p.paths.length === 1 && isPicture(p.paths[0]));
      }
      if (p.type === "enter" || p.type === "over") {
        if (picture) light(under(p.position, stickers ? "[data-stickers]" : "[data-album]"));
        else setOver(true);
      } else if (p.type === "leave") {
        setOver(false);
        light(null);
      } else if (p.type === "drop") {
        setOver(false);
        light(null);
        if (stickers) return stickerDrop.take?.(p.paths, inPage(p.position));
        if (p.paths.length === 1 && isPicture(p.paths[0])) {
          const key = under(p.position, "[data-album]")?.getAttribute("data-album");
          if (key) dropCover(key, p.paths[0]);
          else toast(tx("Drop a picture on an album in the Library to make it the cover"));
          return;
        }
        if (p.paths.length) {
          // One song dropped here is meant to be heard; more, or a folder, are only added.
          const one = p.paths.length === 1 && AUDIO_EXTENSIONS.some((x) => p.paths[0].toLowerCase().endsWith(`.${x}`));
          api.libraryAdd(p.paths, one);
          toast(txn(p.paths.length, "Adding {n} item…", "Adding {n} items…"));
        }
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, []);
  return (
    <AnimatePresence>
      {over && (
        <motion.div
          className="drop-overlay"
          initial={{ opacity: 0, scale: 0.98 }}
          animate={{ opacity: 1, scale: 1 }}
          exit={{ opacity: 0, scale: 0.98 }}
          transition={{ duration: 0.15 }}
        >
          <div style={{ textAlign: "center" }}>
            <div className="big">{tx("Drop to feel it")}</div>
            <div style={{ color: "rgba(255,255,255,0.7)", marginTop: 6 }}>{tx("MP3, FLAC, WAV, AIFF, M4A, OGG, or whole folders")}</div>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

export function Toasts() {
  const toasts = useStore((s) => s.toasts);
  const scan = useStore((s) => s.scan);
  const trouble = useStore((s) => s.saveTrouble);
  return (
    <div className="toasts">
      <AnimatePresence>
        {trouble && (
          <motion.div key="trouble" className="toast error" role="alert" initial={{ opacity: 0, y: 10 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }}>
            {tx("Your changes can't be saved: {why}. PalmSong keeps trying.", { why: fromRust(trouble) })}
          </motion.div>
        )}
        {scan && (
          <motion.div key="scan" className="toast with-button" initial={{ opacity: 0, y: 10 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }}>
            <span className="tabular">{tx("Scanning {done} / {total}…", { done: scan.done, total: scan.total })}</span>
            <button className="btn small" onClick={() => api.scanStop()}>{tx("Cancel")}</button>
          </motion.div>
        )}
        {toasts.map((t) => (
          <motion.div
            key={t.id}
            className={`toast ${t.kind}`}
            initial={{ opacity: 0, y: 10, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: rtl ? -20 : 20 }}
            transition={{ type: "spring", stiffness: 500, damping: 35 }}
          >
            {t.text}
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}
