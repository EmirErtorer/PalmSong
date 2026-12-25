// Share a lyric: pick up to four lines of a song and save them on its cover,
// as a picture or as a short clip that moves with the song.
import { save } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, coverUrl } from "../lib/api";
import { calm } from "../lib/motion";
import { SIZES, film, loadImage, painter, pick, videoType, type Shape } from "../lib/shareCard";
import { getState, livePosition, setState, toast, useStore } from "../lib/store";
import type { Lyrics, Picture, Track } from "../lib/types";
import { Segmented, Toggle } from "./Controls";
import { delayOf, lineAt } from "../lib/lyrics";
import { Sheet } from "./Sheet";
import { fromRust, percent, tx, txc } from "../i18n";
import { isMac, safeName } from "../lib/os";

/** Lines on one card at most. */
const MOST = 4;

export const shareLyric = (t: Track) => setState({ sharing: t });

/** Mounted once, in the app. */
export function ShareCardHost() {
  const t = useStore((s) => s.sharing);
  return t ? <ShareCard key={t.id} t={t} /> : null;
}

const fileName = (t: Track) => safeName(`${t.title} - ${t.artist ?? "PalmSong"}`);

function ShareCard({ t }: { t: Track }) {
  const [lyrics, setLyrics] = useState<Lyrics | null | undefined>(undefined);
  const [picture, setPicture] = useState<Picture | null>(null);
  const [images, setImages] = useState<(HTMLImageElement | null)[]>([null, null]);
  const [shape, setShape] = useState<Shape>("story");
  const [translated, setTranslated] = useState(true);
  const [[first, last], setRange] = useState([0, 0]);
  const [filming, setFilming] = useState<number | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const stop = useRef(false);
  // The moment it was opened at, when this is the song playing.
  const [now] = useState(() => (getState().player?.track?.id === t.id ? livePosition() : 30));
  const late = useMemo(() => delayOf(t.path), [t.path]);

  useEffect(() => {
    stop.current = false;
    let live = true;
    api
      .lyrics(t.id)
      .catch(() => null)
      .then((l) => {
        if (!live) return;
        setLyrics(l);
        const at = l && l.timing !== "none" ? Math.max(0, lineAt(l, now - late)) : 0;
        setRange([at, at]);
      });
    api.picture(t.id).then((p) => live && setPicture(p), () => {});
    Promise.all([loadImage(coverUrl(t.cover)), loadImage("/logo.svg")]).then((i) => live && setImages(i));
    return () => {
      live = false;
      stop.current = true;
    };
  }, [t, now, late]);
  useEffect(() => {
    list.current?.querySelector(".on")?.scrollIntoView({ block: "center" });
  }, [lyrics]);

  const tr = lyrics?.translation;
  const card = useMemo(() => {
    const p = pick(lyrics ?? null, first, last, late, now, t.duration ?? picture?.duration ?? 0);
    const translation = tr && translated ? tr.lines.slice(first, last + 1) : [];
    return { ...p, translation, track: t, shape, picture, cover: images[0], logo: images[1] };
  }, [lyrics, first, last, late, now, t, tr, translated, shape, picture, images]);
  const paint = useMemo(() => painter(card), [card]);
  const seconds = card.to - card.from;

  // The card plays in a loop, with a rest at the end.
  const busy = filming != null;
  useEffect(() => {
    const g = canvas.current?.getContext("2d");
    if (!g || busy) return;
    if (calm.matches) return paint(g, null);
    const t0 = performance.now();
    let frame = 0;
    const step = () => {
      const at = ((performance.now() - t0) / 1000) % (seconds + 1);
      paint(g, card.from + Math.min(at, seconds));
      frame = requestAnimationFrame(step);
    };
    step();
    return () => cancelAnimationFrame(frame);
  }, [paint, card, seconds, busy]);

  const choose = (k: number) => {
    if (busy) return;
    // Beside the lines chosen: one more. One of their ends: one less.
    if (k === first - 1 && last - k < MOST) setRange([k, last]);
    else if (k === last + 1 && k - first < MOST) setRange([first, k]);
    else if (k === first && last > first) setRange([k + 1, last]);
    else if (k === last && last > first) setRange([first, k - 1]);
    else setRange([k, k]);
  };

  const still = () => {
    const c = document.createElement("canvas");
    [c.width, c.height] = SIZES[shape];
    paint(c.getContext("2d")!, null);
    return new Promise<Blob>((done, fail) => c.toBlob((b) => (b ? done(b) : fail(new Error(tx("The picture couldn't be made.")))), "image/png"));
  };
  const keep = async (kind: string, saved: string, ext: string, make: () => Promise<Blob | null>) => {
    try {
      const path = await save({ defaultPath: `${fileName(t)}.${ext}`, filters: [{ name: kind, extensions: [ext] }] });
      if (!path) return;
      const blob = await make();
      if (!blob) return;
      await api.saveShared(path, new Uint8Array(await blob.arrayBuffer()));
      toast(saved);
    } catch (e) {
      toast(fromRust(e), "error");
    } finally {
      setFilming(null);
    }
  };
  const type = videoType();
  const copy = async () => {
    try {
      // The Mac's web view only allows it in the instant of the click, so the
      // app does it there.
      if (isMac) await api.copyPicture(new Uint8Array(await (await still()).arrayBuffer()));
      else await navigator.clipboard.write([new ClipboardItem({ "image/png": still() })]);
      toast(tx("Copied the picture"));
    } catch {
      toast(tx("The picture couldn't be copied. Save it instead."), "error");
    }
  };
  const video = () =>
    keep(tx("Video"), tx("Saved the video"), type!.slice(6), () => {
      setFilming(0);
      const c = canvas.current!;
      const g = c.getContext("2d")!;
      return film(c, type!, seconds + 0.4, (at) => paint(g, card.from + Math.min(at, seconds)), () => stop.current, setFilming);
    });

  return (
    <Sheet title={tx("Share a lyric")} className="share" onClose={() => setState({ sharing: null })}>
      <div className="share-body">
        <div className={`share-card ${shape}`}>
          <canvas ref={canvas} width={SIZES[shape][0]} height={SIZES[shape][1]} aria-label={tx("The card: {words}", { words: card.words.map((l) => l.map((w) => w.text).join(" ")).join(" / ") || t.title })} />
        </div>
        <div className="share-side">
          {lyrics?.lines.length ? (
            <>
              <div className="muted">{tx("Pick up to {n} lines that follow each other.", { n: MOST })}</div>
              <div className="share-lines" ref={list}>
                {lyrics.lines.map((l, k) => (
                  <button key={k} className={k >= first && k <= last ? "on" : ""} aria-pressed={k >= first && k <= last} onClick={() => choose(k)}>
                    {l.text}
                  </button>
                ))}
              </div>
            </>
          ) : (
            <div className="share-lines empty muted">{lyrics === undefined ? tx("Finding the words…") : tx("This song has no lyrics, so the card shows the song itself.")}</div>
          )}
          <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap", gap: 12 }}>
            <Segmented
              id="share-shape"
              value={shape}
              options={[
                { value: "story", label: tx("Tall") },
                { value: "square", label: txc("shape", "Square") },
              ]}
              onChange={(s) => !busy && setShape(s)}
            />
            {tr && (
              <span className="row" style={{ gap: 10 }}>{tx("Translation")}{" "}<Toggle label={tx("Show the translation")} on={translated} onChange={(v) => !busy && setTranslated(v)} />
              </span>
            )}
          </div>
          <div className="share-go">
            <button className="btn" disabled={busy} onClick={copy}>{tx("Copy")}</button>
            <button className="btn" disabled={busy} onClick={() => keep(tx("Picture"), tx("Saved the picture"), "png", still)}>{tx("Save picture…")}</button>
            {type && (
              <button className="btn primary" disabled={busy} onClick={video}>
                {busy ? tx("Filming {done}", { done: percent(filming) }) : tx("Save {seconds} s video…", { seconds: Math.round(seconds) })}
              </button>
            )}
          </div>
          {type && (
            <div className="faint" style={{ fontSize: 12 }}>{tx("The video has no sound: add the song in the app you post it with.")}</div>
          )}
        </div>
      </div>
    </Sheet>
  );
}
