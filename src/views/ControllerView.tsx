// How the controller looks: its colours, stickers and light, on the controller itself.
import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState, type RefObject } from "react";
import { api } from "../lib/api";
import { canRedo, canUndo, forgetSteps, lookOn, looksOf, redo, settleLook, undo, type Side, type Sticker } from "../lib/looks";
import { toast, useStore } from "../lib/store";
import { No3D, useController, type Shown } from "../components/Controller3D";
import { Segmented } from "../components/Controls";
import { ColourCard } from "../components/design/ColourCard";
import { LightCard } from "../components/design/LightCard";
import { LooksMenu } from "../components/design/LooksMenu";
import { StickerBar, copySticker, takeOff } from "../components/design/StickerBar";
import { StickersCard, addPictures, readFile } from "../components/design/StickersCard";
import type { Editor } from "../components/controller/editor";
import { IconLock, IconMinus, IconPlus, IconRedo, IconUndo } from "../components/Icons";
import { stickerDrop } from "../components/PlaylistCover";
import { useFrame } from "../lib/frames";
import { fromRust, tx, txc } from "../i18n";
import { safeName, shortcut } from "../lib/os";

const LOCK_KEY = "palmsong.stickersLocked";

export function ControllerView() {
  const ready = useStore((s) => !!s.settings && !!s.looks);
  return ready ? <Design /> : null;
}

/** The controller with its editor. The editor is null until the 3D part is there. */
function useEditor(shown: Shown | "failed" | null, host: RefObject<HTMLElement | null>) {
  const [editor, setEditor] = useState<Editor | null>(null);
  const [picked, setPicked] = useState<Sticker | null>(null);
  const [side, setSide] = useState<Side>("front");
  const outline = useRef<SVGPathElement>(null);
  const handle = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!shown || shown === "failed") return;
    let gone = false;
    let made: Editor | null = null;
    shown.turnByHand(shown.s, true);
    void import("../components/controller/editor").then((m) => {
      if (gone) return;
      made = new m.Editor(shown.s, host.current!, { path: outline.current!, handle: handle.current! }, { picked: setPicked, side: setSide });
      setEditor(made);
    });
    return () => {
      gone = true;
      made?.stop();
      shown.turnByHand(shown.s, false);
    };
  }, [shown, host]);
  return { editor, picked, side, outline, handle };
}

function Design() {
  const host = useRef<HTMLDivElement>(null);
  const shown = useController(host);
  const { editor, picked, side, outline, handle } = useEditor(shown, host);
  const scene = shown && shown !== "failed" ? shown : null;
  const look = useStore(lookOn);
  const looks = useStore(looksOf);
  const [saving, setSaving] = useState(false);
  const [locked, setLocked] = useState(() => localStorage.getItem(LOCK_KEY) === "1");
  useEffect(() => {
    if (editor) editor.locked = locked;
  }, [editor, locked]);
  const lock = () => {
    localStorage.setItem(LOCK_KEY, locked ? "0" : "1");
    if (!locked) editor?.pick(null);
    setLocked(!locked);
  };
  useFrame((dt, now) => scene?.frame(scene.s, dt, now, false));
  useEffect(
    () => () => {
      settleLook();
      forgetSteps();
    },
    [],
  );

  // Undo, another look or a change elsewhere may take the picked one away or change it.
  useEffect(() => {
    if (editor && picked) editor.pick(look.stickers.some((s) => s.id === picked.id) ? picked.id : null);
    // Only when the look changes: while one is dragged, the editor says what it's like.
  }, [look, editor]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!editor) return;
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      // Typing has its own keys, and so does what's open over the page.
      if (e.defaultPrevented || t.closest?.("input, textarea, select") || document.querySelector(".menu, .sheet-backdrop, .confirm-backdrop")) return;
      const mod = e.metaKey || e.ctrlKey;
      const k = e.key.toLowerCase();
      const did = (f: () => void) => (e.preventDefault(), f());
      if (mod && k === "z") return did(() => (editor.settle(), e.shiftKey ? redo() : undo()));
      if (mod && k === "y") return did(() => (editor.settle(), redo()));
      if (k === "escape") return did(() => editor.cancel() || editor.pick(null));
      const s = editor.current();
      if (!s) return;
      if (mod && k === "d") return did(() => copySticker(editor, s));
      if (mod || e.altKey) return;
      if (k === "delete" || k === "backspace") return did(() => takeOff(editor, s.id));
      const by = e.shiftKey ? 5 : 1;
      const move = { arrowleft: [-by, 0], arrowright: [by, 0], arrowup: [0, by], arrowdown: [0, -by] }[k];
      if (move) return did(() => editor.nudge(move[0], move[1]));
      if (k === "+" || k === "=") return did(() => editor.change({ size: s.size + 1 }));
      if (k === "-") return did(() => editor.change({ size: s.size - 1 }));
      if (k === "[" || k === "]") did(() => editor.change({ turn: s.turn + (k === "[" ? -5 : 5) }));
    };
    const paste = (e: ClipboardEvent) => {
      const files = [...(e.clipboardData?.files ?? [])].filter((f) => f.type.startsWith("image/"));
      if (!files.length) return;
      e.preventDefault();
      void addPictures(editor, files.map((f) => async () => f));
    };
    window.addEventListener("keydown", key);
    window.addEventListener("paste", paste);
    stickerDrop.take = (files, at) => void addPictures(editor, files.map(readFile), at);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("paste", paste);
      stickerDrop.take = null;
    };
  }, [editor]);

  const picture = async () => {
    if (!scene) return;
    setSaving(true);
    try {
      const path = await save({ defaultPath: `${safeName(look.name)}.png`, filters: [{ name: tx("Picture"), extensions: ["png"] }] });
      if (!path) return;
      const { takePicture } = await import("../components/controller/picture");
      await api.saveShared(path, new Uint8Array(await (await takePicture(scene.s, look.name)).arrayBuffer()));
      toast(tx("Saved the picture"));
    } catch (e) {
      toast(fromRust(e), "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="design">
      <div className="design-head">
        <h1>{tx("Controller")}</h1>
        <div className="row">
          <button className="icon-btn" title={tx("Undo ({shortcut})", { shortcut: shortcut("Z") })} aria-label={tx("Undo")} disabled={!canUndo()} onClick={() => (editor?.settle(), undo())}>
            <IconUndo />
          </button>
          <button className="icon-btn" title={tx("Redo ({shortcut})", { shortcut: shortcut("⇧Z") })} aria-label={tx("Redo")} disabled={!canRedo()} onClick={() => (editor?.settle(), redo())}>
            <IconRedo />
          </button>
          <button className="btn" disabled={!scene || saving} onClick={picture}>{tx("Save as picture…")}</button>
          <LooksMenu key={looks.current} />
        </div>
      </div>
      <div className="card design-stage" data-stickers>
        <div ref={host} className="design-canvas" role="img" aria-label={tx("The controller. Drag it to turn it, scroll to come closer.")}>
          {shown === "failed" && <No3D />}
        </div>
        <svg className="design-outline" aria-hidden>
          <path ref={outline} />
        </svg>
        <div ref={handle} className="design-handle" title={tx("Drag to turn it and change its size")} />
        {scene && (
          <div className="design-tools">
            <Segmented
              id="design-side"
              value={side}
              options={[
                { value: "front", label: txc("side of the controller", "Front") },
                { value: "back", label: txc("side of the controller", "Back") },
              ]}
              onChange={(v) => editor?.face(v)}
            />
            <span className="row design-zoom">
              <button className="icon-btn" title={tx("Further away")} onClick={() => editor?.nearer(1 / 1.4)}>
                <IconMinus />
              </button>
              <button className="icon-btn" title={tx("Closer")} onClick={() => editor?.nearer(1.4)}>
                <IconPlus />
              </button>
            </span>
            <button
              className={`btn small ${locked ? "primary" : ""}`}
              aria-pressed={locked}
              title={locked ? tx("Let stickers be moved on the controller again") : tx("Keep stickers still while you turn the controller")}
              onClick={lock}
            >
              <IconLock open={!locked} /> {locked ? tx("Stickers locked") : tx("Lock stickers")}
            </button>
            <FeelIt scene={scene} />
          </div>
        )}
        <div className="design-strip">
          {editor && picked ? <StickerBar editor={editor} s={picked} /> : <div className="design-hint faint">{tx("Drag the controller to turn it, scroll to come closer.")} {locked ? tx("Pick a sticker from the list to move it.") : tx("Stickers go anywhere but on the buttons and sticks.")}</div>}
        </div>
      </div>
      <div className="col side design-side">
        <ColourCard />
        <StickersCard editor={editor} picked={picked?.id ?? null} />
        <LightCard />
      </div>
    </div>
  );
}

/** Shows the vibration on the look: the music's while something plays, else a few pulses. */
function FeelIt({ scene }: { scene: Shown }) {
  const playing = useStore((s) => s.player?.state === "playing");
  const device = useStore((s) => s.device);
  const [on, setOn] = useState(false);
  useEffect(() => {
    scene.s.feel = on && playing;
    return () => void (scene.s.feel = false);
  }, [on, playing, scene]);
  const pulses = () => {
    scene.demo(scene.s, device?.connected ? 8 : 4);
    if (device?.connected) api.deviceTest("beat-120", device.haptic_stream ? "audio" : "rumble").catch((e) => toast(fromRust(e), "error"));
  };
  return (
    <button
      className={`btn small ${playing && on ? "primary" : ""}`}
      aria-pressed={playing ? on : undefined}
      title={playing ? tx("Show what your hands feel while the song plays") : tx("Test pulse")}
      onClick={() => (playing ? setOn(!on) : pulses())}
    >{tx("Feel it")}</button>
  );
}
