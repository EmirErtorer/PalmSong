// The song's words, lit word by word as they're sung: the band under the
// controller on Feel, and the Lyrics page.
import { useEffect, useState, type ReactNode } from "react";
import { api } from "../../lib/api";
import { delayOf, lineAt, saveDelay, useOriginalLeads } from "../../lib/lyrics";
import { livePosition, setState, useStore } from "../../lib/store";
import type { Lyrics as LyricsData, LyricsState } from "../../lib/types";
import { useLoad } from "../../lib/useLoad";
import { HideButton, Segmented, useHidden } from "../Controls";
import { useFrame } from "../../lib/frames";
import { IconLyrics, IconTap } from "../Icons";
import { LyricsBar, TAP } from "./LyricsBar";
import { BandSettings, BandTools, LyricsPage, LyricsProgress, NoLyrics, TimesProgress, useSettingsPanel } from "./LyricsPage";
import { Roll } from "./Roll";
import { SingersEdit } from "./SingersEdit";
import { TapTiming } from "./TapTiming";
import { WordsEdit } from "./WordsEdit";
import { tx } from "../../i18n";

export type Editor = "words" | "timing" | "singers" | "translation";

/** Tap timing or the singers were asked for on Feel: the Lyrics page opens
 *  with them, since they need its room. */
let editNext: Editor | null = null;

/** A translation with nothing in it counts as none. */
const withoutEmpty = (l: LyricsData | null) => (l?.translation && !l.translation.lines.some((x) => x) ? { ...l, translation: undefined } : l);

/** `page`: the Lyrics page (full size, with its own settings); otherwise the
 *  band under the controller on Feel. */
export function Lyrics({ page = false }: { page?: boolean }) {
  const id = useStore((s) => (s.player?.listening ? null : (s.player?.track?.id ?? null)));
  const path = useStore((s) => s.player?.track?.path ?? "");
  const ready = useStore((s) => !!s.prepared[path]);
  const written = useStore((s) => s.lyricsAt[path] ?? 0);
  const stage = useStore((s) => s.songProgress[path]?.stage ?? null);
  const canWrite = useStore((s) => !!s.settings?.writeLyrics && !!s.lyricsModel?.installed);
  const [editing, setEditing] = useState<Editor | null>(null);
  const [original, swap] = useOriginalLeads();
  const [saved, setSaved] = useState(0);
  const [lyrics, setLyrics] = useState<LyricsData | null>(null);
  const [state, setLyricsState] = useState<LyricsState | null>(null);
  const [hidden, toggle] = useHidden("palmsong.lyricsHidden");
  // Hide is for the band on Feel; the Lyrics page always shows the words.
  const hide = hidden && !page;
  const settings = useSettingsPanel();
  const [at, setAt] = useState({ line: -1, word: -1 });
  const [delay, setDelayState] = useState(0);
  useEffect(() => setDelayState(delayOf(path)), [path]);
  const setDelay = (d: number) => setDelayState(saveDelay(path, d));

  useEffect(() => {
    setLyrics(null);
    setEditing(null);
  }, [id]);

  // Again once the song map is ready, as plain lyrics are lined up with it. Not while they're
  // being edited, which would put the work away.
  const busy = !!editing;
  useLoad(
    () => (id && !busy ? api.lyrics(id) : null),
    (l) => setLyrics(withoutEmpty(l)),
    [id, ready, written, saved, busy, canWrite],
  );
  // What's happening when there are none yet.
  useLoad(
    () => {
      setLyricsState(null);
      return id ? api.lyricsState(id) : null;
    },
    setLyricsState,
    [id, ready, written, saved, stage, canWrite],
  );

  useFrame(() => {
    if (!lyrics || hide || editing || lyrics.timing === "none") return;
    const t = livePosition() - delay;
    const line = lineAt(lyrics, t);
    const words = line >= 0 ? lyrics.lines[line].words : [];
    let word = -1;
    for (let k = 0; k < words.length && words[k].start <= t; k++) word = k;
    if (line !== at.line || word !== at.word) setAt({ line, word });
  });

  useEffect(() => {
    if (!page || !lyrics || !editNext) return;
    setEditing(editNext);
    editNext = null;
  }, [page, lyrics]);

  const shell = (content: ReactNode, bar?: ReactNode) =>
    page ? (
      <LyricsPage settings={settings} bar={bar}>
        {content}
      </LyricsPage>
    ) : (
      <>
        {content}
        <BandSettings settings={settings} />
      </>
    );

  const writing = !lyrics && (state === "waiting" || state === "noneFound");
  if (hide && (lyrics || writing)) {
    return (
      <div className="lyrics hidden">
        <HideButton hidden onToggle={toggle} name={<IconLyrics />} title={tx("Show the lyrics")} />
      </div>
    );
  }
  if (!lyrics) {
    if (writing && !(page && !id)) return shell(<LyricsProgress page={page} state={state} path={path} settings={settings} onHide={toggle} />);
    return page ? shell(<NoLyrics song={!!id} state={state} onSettings={() => settings.setOpen(true)} />) : null;
  }

  const edit = (what: Editor) => {
    if ((what === "timing" || what === "singers") && !page) {
      editNext = what;
      return setState({ view: "lyrics" });
    }
    setEditing(what);
  };
  if (editing && id) {
    const now = () => lineAt(lyrics, livePosition() - delay);
    const kinds: { value: Editor; label: string }[] = [
      { value: "words", label: tx("Words") },
      { value: "timing", label: tx("Tap timing") },
      { value: "singers", label: tx("Singers") },
      ...(lyrics.translation ? [{ value: "translation" as const, label: tx("Translation") }] : []),
    ];
    const common = {
      id,
      path,
      lyrics,
      delay,
      onDone: (done: boolean) => {
        setEditing(null);
        if (!done) return;
        // The taps were made with the delay in them.
        if (editing === "timing") setDelay(0);
        setSaved(Date.now());
      },
      // Lines without times can't be kept in an .lrc: those come first.
      children: lyrics.timing !== "none" && <Segmented id="lyrics-edit-what" value={editing} options={kinds} onChange={edit} />,
    };
    return shell(
      <div className={`lyrics editing ${page ? "lyrics-page-edit" : ""}`}>
        {editing === "timing" ? (
          <TapTiming {...common} startAt={now()} />
        ) : editing === "singers" ? (
          <SingersEdit {...common} lineNow={now} />
        ) : (
          <WordsEdit key={editing} {...common} translation={editing === "translation"} startAt={at.line} />
        )}
      </div>,
    );
  }
  if (lyrics.timing === "none") {
    return shell(
      <div className={page ? "lyrics-page-msg" : "lyrics"}>
        <TimesProgress path={path} />
        {page && (
          <div className="lyrics-plain">
            {lyrics.lines.map((l, i) => (
              <div key={i}>{l.text}</div>
            ))}
          </div>
        )}
        {page ? (
          <button className="btn" onClick={() => edit("timing")} title={TAP}>
            <IconTap />{tx("Tap the timing yourself")}</button>
        ) : (
          <BandTools settings={settings} onHide={toggle} title={tx("Hide the words")} />
        )}
      </div>,
    );
  }
  const tr = lyrics.translation;
  const roll = <Roll lyrics={lyrics} tr={tr} at={at} translationFirst={!!tr && !original} delay={delay} big={page} />;
  const bar = (
    <LyricsBar
      lyrics={lyrics}
      path={path}
      delay={delay}
      setDelay={setDelay}
      original={original}
      onSwap={swap}
      onEdit={edit}
      onHide={toggle}
      page={page}
      settings={settings.button}
    />
  );
  if (page) return shell(roll, bar);
  return shell(
    <div className={`lyrics ${tr ? "translated" : ""} ${delay !== 0 ? "nudged" : ""} ${settings.open ? "tools-on" : ""}`}>
      {roll}
      {bar}
    </div>,
  );
}
