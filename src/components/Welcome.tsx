// The first minute: connect the controller, learn how each instrument feels, the four modes, and
// how to start. Works with mouse, keyboard and controller. Settings can show it again.
import { motion } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { api, on } from "../lib/api";
import { startListening } from "../lib/listen";
import { openPicker, updateParams, updateSettings, useStore } from "../lib/store";
import type { FeelMode, Hand, Instrument } from "../lib/types";
import { pickFiles } from "../views/FeelView";
import { Controller3D } from "./Controller3D";
import { Key, Slider } from "./Controls";
import { useFrame } from "../lib/frames";
import { IconBluetooth, IconFolder, IconLibrary, IconListen, IconPlay, IconPlus, IconUsb } from "./Icons";
import { LinkHint, linkDot, linkName } from "./LinkStatus";
import { bluetoothSettings, isMac, modKey, thisComputer, yourComputer } from "../lib/os";

const STEPS = ["Connect", "How it feels", "Four ways to feel", "Start"];

const inHand = (hand: Hand, melody: boolean) => (hand === "both" ? "in both hands" : `in your ${(hand === "left") === melody ? "left" : "right"} hand`);

const INSTRUMENTS: { id: Instrument; name: string; what: string; feel: (hand: Hand) => string }[] = [
  { id: "kick", name: "Kick", what: "The big drum. It carries the beat.", feel: () => "A deep thump in both hands" },
  { id: "snare", name: "Snare", what: "The sharp drum that answers the kick.", feel: () => "A crisp knock in both hands" },
  { id: "hat", name: "Hi-hat", what: "The small cymbals that keep the time.", feel: () => "Light, quick ticks in both hands" },
  { id: "bass", name: "Bass", what: "The low notes under everything.", feel: (h) => `A slow, heavy hum, strongest ${inHand(h, false)}` },
  { id: "voice", name: "Voice", what: "The singing, with its tune.", feel: (h) => `A buzz that gets finer as the voice goes up, ${inHand(h, true)}` },
  { id: "melody", name: "Instruments", what: "Guitar, piano, strings, synths.", feel: (h) => `Softer, shorter notes, ${inHand(h, true)}` },
];

const MODES: { id: FeelMode; name: string; text: string }[] = [
  { id: "song", name: "Song", text: "The whole song: the tune, the bass and the drums, each in its place. For songs from your library. The first time, a song takes a minute or two to get ready." },
  { id: "subwoofer", name: "Subwoofer", text: "Only the bass, like standing next to a big speaker." },
  { id: "beat", name: "Beat", text: "Only the drums: one hit for every kick, snare and hi-hat." },
  { id: "hybrid", name: "Hybrid", text: "The drums, with a soft bass under them." },
];

export function Welcome() {
  const open = useStore((s) => s.ready && s.settings?.welcomed === false);
  return open ? <Steps /> : null;
}

function Steps() {
  const [step, setStep] = useState(0);
  const connected = useStore((s) => !!s.device?.connected);
  const last = STEPS.length - 1;
  useEffect(() => {
    api.touring(true);
    return () => {
      api.touring(false);
    };
  }, []);
  const finish = (then?: () => void) => {
    updateSettings((s) => ({ ...s, welcomed: true }));
    then?.();
  };
  const go = (d: number) => setStep((s) => Math.min(last, Math.max(0, s + d)));
  // The instruments have their own use for Cross and the D-pad.
  useEffect(() => {
    const un = on.pad((b) => {
      if (b === "r1" || (b === "cross" && step !== 1 && step !== last)) go(1);
      if (b === "l1" || b === "circle") go(-1);
    });
    return () => {
      un.then((f) => f());
    };
  }, [step]);
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => title.current?.focus(), [step]);

  return (
    <div className="welcome" role="dialog" aria-modal="true" aria-label="Welcome to PalmSong">
      <div className="welcome-top drag" data-tauri-drag-region>
        <button className="btn small" style={{ WebkitAppRegion: "no-drag" } as never} onClick={() => finish()}>
          Skip
        </button>
      </div>
      <div className="welcome-body">
        <motion.div key={step} className="welcome-step" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.2 }}>
          <div className="kicker">
            {String(step + 1).padStart(2, "0")} — {STEPS[step]}
          </div>
          {step === 0 && <Connect head={title} />}
          {step === 1 && <Feel head={title} />}
          {step === 2 && <Modes head={title} />}
          {step === 3 && <Start head={title} finish={finish} />}
        </motion.div>
      </div>
      <div className="welcome-foot">
        <button className="btn" onClick={() => go(-1)} style={{ visibility: step ? "visible" : "hidden" }}>
          Back
        </button>
        <div className="welcome-dots" aria-label={`Step ${step + 1} of ${STEPS.length}`}>
          {STEPS.map((s, i) => (
            <span key={s} className={`dot ${i === step ? "on" : ""}`} />
          ))}
        </div>
        <button className={`btn ${step < last ? "primary" : ""}`} onClick={() => (step < last ? go(1) : finish())}>
          {step === last ? "Look around" : step === 0 && !connected ? "Go on without it" : "Continue"}
        </button>
      </div>
    </div>
  );
}

type Head = { head: React.RefObject<HTMLHeadingElement | null> };

function Title({ head, children, sub }: Head & { children: ReactNode; sub: ReactNode }) {
  return (
    <>
      <h1 ref={head} tabIndex={-1}>
        {children}
      </h1>
      <div className="muted welcome-sub">{sub}</div>
    </>
  );
}

function Connect({ head }: Head) {
  const device = useStore((s) => s.device);
  return (
    <>
      <Title head={head} sub="PalmSong turns music into touch. You hold a PlayStation DualSense controller, and each part of a song moves under your hands.">
        Music you can <span className="hot-text">hold</span>
      </Title>
      <div className="welcome-stage">
        <Controller3D />
      </div>
      {device?.connected ? (
        <>
          <div className="welcome-status">
            <span className={linkDot(device)} /> Connected over {linkName(device)}
            {device.battery != null && <span className="faint">{device.battery}% battery</span>}
          </div>
          <LinkHint />
        </>
      ) : device?.blocked ? (
        <LinkHint />
      ) : (
        <div className="welcome-ways">
          <div className="card">
            <h3>
              <IconUsb /> Cable
            </h3>
            <div>
              Plug it in with a USB-C cable that carries data. This feels best. If {isMac ? "macOS" : "the system"} asks, click <b>Allow</b>.
            </div>
          </div>
          <div className="card">
            <h3>
              <IconBluetooth /> Bluetooth
            </h3>
            <div>
              Hold <b>Create</b> and the <b>PS button</b> until the light blinks fast. Then pick the controller in {bluetoothSettings}.
            </div>
          </div>
        </div>
      )}
    </>
  );
}

/** What each hand gets, over time, with a line that moves along while it plays. */
function Shape({ shape, started }: { shape: [number[], number[]] | null; started: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useFrame((_, now) => {
    const c = canvas.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    const w = c.clientWidth;
    const h = c.clientHeight;
    if (c.width !== w * dpr) {
      c.width = w * dpr;
      c.height = h * dpr;
    }
    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const css = getComputedStyle(c);
    const [lit, faint] = [css.getPropertyValue("--accent"), css.getPropertyValue("--text-3")];
    const n = shape?.[0].length ?? 1;
    const at = shape ? (now - started) / 10 / n : 1;
    const bars = Math.floor(w / 5);
    for (let side = 0; side < 2; side++) {
      const mid = h * (side ? 0.75 : 0.25);
      for (let i = 0; i < bars; i++) {
        const from = Math.floor((i / bars) * n);
        const to = Math.max(from + 1, Math.floor(((i + 1) / bars) * n));
        const v = shape ? Math.max(...shape[side].slice(from, to)) : 0;
        const size = Math.max(1, v * h * 0.22);
        g.fillStyle = shape && i / bars <= at && at < 1.05 ? lit : faint;
        g.fillRect(i * 5, mid - size, 3, size * 2);
      }
    }
  }, true);
  return (
    <div className="shape">
      <span>Left hand</span>
      <span>Right hand</span>
      <canvas ref={canvas} />
    </div>
  );
}

function Feel({ head }: Head) {
  const connected = useStore((s) => !!s.device?.connected);
  const params = useStore((s) => s.settings!.params);
  const hand = params.song?.melody_hand ?? "right";
  const [sel, setSel] = useState(0);
  const [shape, setShape] = useState<[number[], number[]] | null>(null);
  const [started, setStarted] = useState(0);
  const row = useRef<HTMLDivElement>(null);
  const play = async (i: number) => {
    setSel(i);
    const s = await api.tourPlay(INSTRUMENTS[i].id);
    setShape(s);
    setStarted(performance.now());
  };
  const now = useRef({ sel, play });
  now.current = { sel, play };
  useEffect(() => {
    const un = on.pad((b) => {
      const { sel, play } = now.current;
      const n = INSTRUMENTS.length;
      if (b === "cross") play(sel);
      const d = { left: -1, right: 1, up: -3, down: 3 }[b as string];
      if (d) setSel((sel + d + n) % n);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);
  return (
    <>
      <Title
        head={head}
        sub={
          connected
            ? "Hold the controller and try each one. Then you'll know what you're feeling when a song plays."
            : "Without the controller you can still see what each hand would feel."
        }
      >
        Feel the <span className="hot-text">instruments</span>
      </Title>
      <div className="instruments" ref={row}>
        {INSTRUMENTS.map((x, i) => (
          <button key={x.id} className={`instrument ${i === sel ? "on" : ""}`} onClick={() => play(i)}>
            <span className="instrument-name">
              {x.name} <IconPlay />
            </span>
            <span className="muted">{x.what}</span>
            <span>{x.feel(hand)}</span>
          </button>
        ))}
      </div>
      <Shape shape={shape} started={started} />
      <div className="welcome-strength">
        <Slider label="Strength" value={params.master} min={0} max={1} onChange={(v) => updateParams((p) => ({ ...p, master: v }))} />
        {connected && (
          <span className="faint">
            On the controller: <Key>D-pad</Key> choose · <Key>✕</Key> feel it · <Key>R1</Key> continue
          </span>
        )}
      </div>
    </>
  );
}


function Modes({ head }: Head) {
  const mode = useStore((s) => s.settings!.params.mode);
  return (
    <>
      <Title head={head} sub="Pick one to start with. You can change it at any time, at the top of the Feel page.">
        Four ways to <span className="hot-text">feel</span>
      </Title>
      <div className="modes" role="radiogroup" aria-label="Mode">
        {MODES.map((m) => (
          <button key={m.id} role="radio" aria-checked={m.id === mode} className={`mode-card ${m.id === mode ? "on" : ""}`} onClick={() => updateParams((p) => ({ ...p, mode: m.id }))}>
            <h2>{m.name}</h2>
            <span className="muted">{m.text}</span>
          </button>
        ))}
      </div>
    </>
  );
}

/** The gestures on the touchpad, here and in Settings. */
export function TouchGuide() {
  return (
    <dl className="keys">
      <dt>
        <Key>1 finger</Key> <Key>↕</Key>
      </dt>
      <dd>Scroll and move the highlight</dd>
      <dt>
        <Key>1 finger</Key> <Key>↔</Key>
      </dt>
      <dd>Previous or next page</dd>
      <dt>
        <Key>1 finger</Key> <Key>click</Key>
      </dt>
      <dd>Choose</dd>
      <dt>
        <Key>2 fingers</Key> <Key>↕</Key>
      </dt>
      <dd>Stronger or weaker</dd>
      <dt>
        <Key>2 fingers</Key> <Key>↔</Key>
      </dt>
      <dd>Previous or next song</dd>
      <dt>
        <Key>2 fingers</Key> <Key>click</Key>
      </dt>
      <dd>Play or pause</dd>
    </dl>
  );
}

/** What the buttons do, here and in Settings. */
export function ButtonGuide() {
  return (
    <dl className="keys">
      <dt>
        <Key>▲</Key> <Key>▼</Key> <Key>◀</Key> <Key>▶</Key>
      </dt>
      <dd>Move around (or the left stick)</dd>
      <dt>
        <Key>✕</Key>
      </dt>
      <dd>Choose</dd>
      <dt>
        <Key>◯</Key>
      </dt>
      <dd>Back, or close</dd>
      <dt>
        <Key>△</Key>
      </dt>
      <dd>More for a song</dd>
      <dt>
        <Key>L2</Key> <Key>R2</Key>
      </dt>
      <dd>Previous or next page</dd>
      <dt>
        <Key>□</Key>
      </dt>
      <dd>Play or pause</dd>
      <dt>
        <Key>L1</Key> <Key>R1</Key>
      </dt>
      <dd>Previous or next song</dd>
      <dt>
        <Key>Create</Key> <Key>▲</Key> <Key>▼</Key>
      </dt>
      <dd>Stronger or weaker</dd>
      <dt>
        <Key>Create</Key> <Key>◀</Key> <Key>▶</Key>
      </dt>
      <dd>Change the mode</dd>
      <dt>
        <Key>Options</Key>
      </dt>
      <dd>Open the queue</dd>
    </dl>
  );
}

function Start({ head, finish }: Head & { finish: (then?: () => void) => void }) {
  const canListen = useStore((s) => s.canListen);
  const songs = useStore((s) => s.library.length);
  const touchpad = useStore((s) => s.settings!.touchpad);
  return (
    <>
      <Title head={head} sub="Use your own music files, or feel what another app plays.">
        What do you want to <span className="hot-text">feel?</span>
      </Title>
      <div className="welcome-start">
        {songs > 0 && (
          <button className="btn primary" onClick={() => finish(() => openPicker(true))}>
            <IconLibrary /> Pick a song
          </button>
        )}
        <button className={`btn ${songs ? "" : "primary"}`} onClick={() => finish(() => pickFiles(false))}>
          <IconPlus /> Add songs
        </button>
        <button className="btn" onClick={() => finish(() => pickFiles(true))}>
          <IconFolder /> Add a folder
        </button>
        {canListen && (
          <button className="btn" onClick={() => finish(() => startListening({ app: null }))}>
            <IconListen /> Any sound on {thisComputer}
          </button>
        )}
      </div>
      <div className="welcome-ways">
        <div className="card">
          <h3>On the controller</h3>
          <ButtonGuide />
          <div className="faint">Only while PalmSong is in front, so your games aren't affected.</div>
        </div>
        <div className="welcome-way">
          {touchpad && (
            <div className="card">
              <h3>On the touchpad</h3>
              <TouchGuide />
            </div>
          )}
          <div className="card">
            <h3>On the keyboard</h3>
            <dl className="keys">
              <dt>
                <Key>space</Key>
              </dt>
              <dd>Play or pause</dd>
              <dt>
                <Key>{modKey}</Key> <Key>K</Key>
              </dt>
              <dd>Find a song</dd>
              <dt>
                <Key>{modKey}</Key> <Key>1</Key> to <Key>6</Key>
              </dt>
              <dd>Feel, Lyrics, Library, Playlists, Play, Settings</dd>
            </dl>
            <div className="faint">The play keys of {yourComputer} work too, also when PalmSong is in the back.</div>
          </div>
        </div>
      </div>
    </>
  );
}
