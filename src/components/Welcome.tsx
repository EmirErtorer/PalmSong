// The first minute: connect the controller, learn how each instrument feels, the four modes,
// what else there is, and how to start. Works with mouse, keyboard and controller. Settings can show it again.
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
import { lookOn, type Look, type Sticker } from "../lib/looks";
import { ButtonCap, useLooks } from "./game/buttons";
import { IconBluetooth, IconFolder, IconLibrary, IconListen, IconPlay, IconPlus, IconUsb } from "./Icons";
import { LinkHint, linkDot, linkName } from "./LinkStatus";
import { percent, rtl, tx } from "../i18n";
import { rich } from "../i18n/rich";
import { anySound, bluetoothSettings, isMac, modKey } from "../lib/os";

const STEPS = [tx("Connect"), tx("How it feels"), tx("Four ways to feel"), tx("What else"), tx("Start")];

const inHand = (hand: Hand, melody: boolean) => (hand === "both" ? tx("in both hands") : (hand === "left") === melody ? tx("in your left hand") : tx("in your right hand"));

const INSTRUMENTS: { id: Instrument; name: string; what: string; feel: (hand: Hand) => string }[] = [
  { id: "kick", name: tx("Kick"), what: tx("The big drum that keeps the beat."), feel: () => tx("A deep thump in both hands") },
  { id: "snare", name: tx("Snare"), what: tx("The sharp drum that answers the kick."), feel: () => tx("A crisp knock in both hands") },
  { id: "hat", name: tx("Hi-hat"), what: tx("The small cymbals that keep the time."), feel: () => tx("Light, quick ticks in both hands") },
  { id: "bass", name: tx("Bass"), what: tx("The low notes."), feel: (h) => tx("A slow, heavy hum, strongest {inhand}", { inhand: inHand(h, false) }) },
  { id: "voice", name: tx("Voice"), what: tx("The singing, with its tune."), feel: (h) => tx("A buzz that gets finer as the voice goes up, {inhand}", { inhand: inHand(h, true) }) },
  { id: "melody", name: tx("Instruments"), what: tx("Guitar, piano, strings, synths."), feel: (h) => tx("Softer, shorter notes, {inhand}", { inhand: inHand(h, true) }) },
];

const MODES: { id: FeelMode; name: string; text: string }[] = [
  { id: "song", name: tx("Song"), text: tx("Voice, bass and drums. The first time you play a song, it takes a moment to prepare.") },
  { id: "subwoofer", name: tx("Subwoofer"), text: tx("Only the bass.") },
  { id: "beat", name: tx("Beat"), text: tx("Only the drums: one hit for every kick, snare and hi-hat.") },
  { id: "hybrid", name: tx("Hybrid"), text: tx("The drums, with a soft bass under them.") },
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

  // On the right to left page the button is on the left, where the Mac has its window buttons.
  const skipDown = rtl && isMac ? 26 : 0;
  return (
    <div className="welcome" role="dialog" aria-modal="true" aria-label={tx("Welcome to PalmSong")}>
      <div className="welcome-top drag" data-tauri-drag-region>
        <button className="btn small" style={{ WebkitAppRegion: "no-drag", marginTop: skipDown } as never} onClick={() => finish()}>{tx("Skip")}</button>
      </div>
      <div className="welcome-body">
        <motion.div key={step} className="welcome-step" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.2 }}>
          <div className="kicker">
            {String(step + 1).padStart(2, "0")} — {STEPS[step]}
          </div>
          {step === 0 && <Connect head={title} />}
          {step === 1 && <Feel head={title} />}
          {step === 2 && <Modes head={title} />}
          {step === 3 && <Also head={title} />}
          {step === 4 && <Start head={title} finish={finish} />}
        </motion.div>
      </div>
      <div className="welcome-foot">
        <button className="btn" onClick={() => go(-1)} style={{ visibility: step ? "visible" : "hidden" }}>{tx("Back")}</button>
        <div className="welcome-dots" aria-label={tx("Step {n} of {total}", { n: step + 1, total: STEPS.length })}>
          {STEPS.map((s, i) => (
            <span key={s} className={`dot ${i === step ? "on" : ""}`} />
          ))}
        </div>
        <button className={`btn ${step < last ? "primary" : ""}`} onClick={() => (step < last ? go(1) : finish())}>
          {step === last ? tx("Look around") : step === 0 && !connected ? tx("Go on without it") : tx("Continue")}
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
      <Title head={head} sub={tx("Hold a PS5 DualSense controller and feel each part of a song.")}>{rich("Feel your <hot>music</hot>", { hot: (s) => <span className="hot-text">{s}</span> })}
      </Title>
      <div className="welcome-stage">
        <Controller3D />
      </div>
      {device?.connected ? (
        <>
          <div className="welcome-status">
            <span className={linkDot(device)} />{" "}{tx("Connected over {link}", { link: linkName(device) })}{" "}
            {device.battery != null && <span className="faint">{tx("Battery at {left}", { left: percent(device.battery / 100) })}</span>}
          </div>
          <LinkHint />
        </>
      ) : device?.blocked ? (
        <LinkHint />
      ) : (
        <div className="welcome-ways">
          <div className="card">
            <h3>
              <IconUsb />{" "}{tx("Cable")}</h3>
            <div>{rich(isMac ? "Use a USB-C data cable for the best feel. If macOS asks, click <b>Allow</b>." : "Use a USB-C data cable for the best feel. If the system asks, click <b>Allow</b>.", { b: (s) => <b>{s}</b> })}</div>
          </div>
          <div className="card">
            <h3>
              <IconBluetooth />{" "}Bluetooth</h3>
            <div>{rich("Hold <b>Create</b> and the <b>PS button</b> until the light blinks fast. Then pick the controller in {place}.", { b: (s) => <b>{s}</b> }, { place: bluetoothSettings })}</div>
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
      <span>{tx("Left hand")}</span>
      <span>{tx("Right hand")}</span>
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
            ? tx("Try each one to learn how it feels.")
            : tx("Without the controller you can still see what each hand would feel.")
        }
      >{rich("Feel the <hot>instruments</hot>", { hot: (s) => <span className="hot-text">{s}</span> })}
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
        <Slider label={tx("Strength")} value={params.master} min={0} max={1} onChange={(v) => updateParams((p) => ({ ...p, master: v }))} />
        {connected && (
          <span className="faint">{rich("On the controller: <key>D-pad</key> choose · <key>✕</key> feel it · <key>R1</key> continue", { key: (s) => <Key>{s}</Key> })}</span>
        )}
      </div>
    </>
  );
}


function Modes({ head }: Head) {
  const mode = useStore((s) => s.settings!.params.mode);
  return (
    <>
      <Title head={head} sub={tx("Pick one to start with. You can change it at any time, at the top of the Feel page.")}>{rich("Four ways to <hot>feel</hot>", { hot: (s) => <span className="hot-text">{s}</span> })}
      </Title>
      <div className="modes" role="radiogroup" aria-label={tx("Mode")}>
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
        <Key>{tx("1 finger")}</Key> <Key>↕</Key>
      </dt>
      <dd>{tx("Scroll and move the highlight")}</dd>
      <dt>
        <Key>{tx("1 finger")}</Key> <Key>↔</Key>
      </dt>
      <dd>{tx("Previous or next page")}</dd>
      <dt>
        <Key>{tx("1 finger")}</Key> <Key>{tx("click")}</Key>
      </dt>
      <dd>{tx("Choose")}</dd>
      <dt>
        <Key>{tx("2 fingers")}</Key> <Key>↕</Key>
      </dt>
      <dd>{tx("Stronger or weaker")}</dd>
      <dt>
        <Key>{tx("2 fingers")}</Key> <Key>↔</Key>
      </dt>
      <dd>{tx("Previous or next song")}</dd>
      <dt>
        <Key>{tx("2 fingers")}</Key> <Key>{tx("click")}</Key>
      </dt>
      <dd>{tx("Play or pause")}</dd>
    </dl>
  );
}

/** What the buttons do: all of them in Settings, the ones to begin with here. */
export function ButtonGuide({ few = false }: { few?: boolean }) {
  return (
    <dl className="keys">
      <dt>
        <Key>▲</Key> <Key>▼</Key> <Key>◀</Key> <Key>▶</Key>
      </dt>
      <dd>{tx("Move around (or the left stick)")}</dd>
      <dt>
        <Key>✕</Key>
      </dt>
      <dd>{tx("Choose")}</dd>
      {!few && (
        <>
          <dt>
            <Key>◯</Key>
          </dt>
          <dd>{tx("Back, or close")}</dd>
          <dt>
            <Key>△</Key>
          </dt>
          <dd>{tx("More for a song")}</dd>
          <dt>
            <Key>L2</Key> <Key>R2</Key>
          </dt>
          <dd>{tx("Previous or next page")}</dd>
        </>
      )}
      <dt>
        <Key>□</Key>
      </dt>
      <dd>{tx("Play or pause")}</dd>
      <dt>
        <Key>L1</Key> <Key>R1</Key>
      </dt>
      <dd>{tx("Previous or next song")}</dd>
      <dt>
        <Key>{tx("Create")}</Key> <Key>▲</Key> <Key>▼</Key>
      </dt>
      <dd>{tx("Stronger or weaker")}</dd>
      {!few && (
        <>
          <dt>
            <Key>{tx("Create")}</Key> <Key>◀</Key> <Key>▶</Key>
          </dt>
          <dd>{tx("Change the mode")}</dd>
          <dt>
            <Key>{tx("Options")}</Key>
          </dt>
          <dd>{tx("Open the queue")}</dd>
        </>
      )}
    </dl>
  );
}

const sticker = (art: string, x: number, z: number, size: number, turn: number): Sticker => ({ id: art, art: `made:${art}`, side: "front", x, z, size, turn, cut: "cut", border: true });

/** A decorated controller, for those who haven't decorated theirs. */
const DECORATED: Look = {
  id: "welcome",
  name: "",
  colour: "02",
  stickers: [sticker("palm", 0, -30, 26, 0), sticker("star", -64, 20, 27, -14), sticker("note", 64, 20, 26, 12)],
};

/** What else there is, each with a small picture. */
function Also({ head }: Head) {
  const looks = useLooks();
  const own = useStore((s) => lookOn(s).stickers.length > 0);
  return (
    <>
      <Title head={head} sub={tx("Each has its own page in the menu.")}>{rich("Also in <hot>PalmSong</hot>", { hot: (s) => <span className="hot-text">{s}</span> })}
      </Title>
      <div className="welcome-also">
        <div className="card">
          <div className="also-picture also-lyrics" aria-hidden>
            <i />
            <i />
            <i />
          </div>
          <h2>{tx("Lyrics")}</h2>
          <span className="muted">{tx("Follow the words as they're sung. PalmSong can write them for songs without lyrics, and translate them.")}</span>
        </div>
        <div className="card">
          <div className="also-picture also-play" aria-hidden>
            {looks.map((look, lane) => (
              <div key={lane}>
                <ButtonCap lane={lane} look={look} size={50} />
                <ButtonCap lane={lane} look={look} size={50} />
              </div>
            ))}
          </div>
          <h2>{tx("Play along")}</h2>
          <span className="muted">{tx("Press the buttons in time with your own songs.")}</span>
        </div>
        <div className="card">
          <div className="also-picture also-controller" aria-hidden inert>
            <Controller3D look={own ? null : DECORATED} />
          </div>
          <h2>{tx("Your controller")}</h2>
          <span className="muted">{tx("Pick its colours and decorate it with stickers.")}</span>
        </div>
      </div>
    </>
  );
}

function Start({ head, finish }: Head & { finish: (then?: () => void) => void }) {
  const canListen = useStore((s) => s.canListen);
  const songs = useStore((s) => s.library.length);
  const downloads = useStore((s) => !s.settings!.askedDownloads && (!s.model?.installed || !s.lyricsModel?.installed));
  return (
    <>
      <Title head={head} sub={tx("Use your own music files, or feel what another app plays.")}>{rich("What do you want to <hot>feel?</hot>", { hot: (s) => <span className="hot-text">{s}</span> })}
      </Title>
      <div className="welcome-start">
        {songs > 0 && (
          <button className="btn primary" onClick={() => finish(() => openPicker(true))}>
            <IconLibrary />{" "}{tx("Pick a song")}</button>
        )}
        <button className={`btn ${songs ? "" : "primary"}`} onClick={() => finish(() => pickFiles(false))}>
          <IconPlus />{" "}{tx("Add songs")}</button>
        <button className="btn" onClick={() => finish(() => pickFiles(true))}>
          <IconFolder />{" "}{tx("Add a folder")}</button>
        {canListen && (
          <button className="btn" onClick={() => finish(() => startListening({ app: null }))}>
            <IconListen />{" "}{anySound}</button>
        )}
      </div>
      {downloads && <div className="muted welcome-downloads">{tx("With your first song, PalmSong offers two optional downloads: Song mode and lyrics.")}</div>}
      <div className="welcome-ways">
        <div className="card">
          <h3>{tx("On the controller")}</h3>
          <ButtonGuide few />
          <div className="faint">{tx("Only while PalmSong is in front, so your games aren't affected.")}</div>
        </div>
        <div className="card">
          <h3>{tx("On the keyboard")}</h3>
          <dl className="keys">
            <dt>
              <Key>{tx("space")}</Key>
            </dt>
            <dd>{tx("Play or pause")}</dd>
            <dt>
              <Key>{modKey}</Key> <Key>K</Key>
            </dt>
            <dd>{tx("Find a song")}</dd>
            <dt>
              <Key>{modKey}</Key> {rich("<key>1</key> to <key>7</key>", { key: (s) => <Key>{s}</Key> })}
            </dt>
            <dd>{tx("Open a page")}</dd>
          </dl>
          <div className="faint">{isMac ? tx("The play keys of your Mac work too, also when PalmSong is in the back.") : tx("The play keys of your computer work too, also when PalmSong is in the back.")}</div>
        </div>
      </div>
      <div className="faint welcome-rest">{tx("All buttons and touchpad gestures are in Settings > Controller.")}</div>
    </>
  );
}
