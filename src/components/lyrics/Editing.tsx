// What the lyrics editors (words, tap timing, singers) have in common.
import { type ReactNode, type RefObject } from "react";
import { api } from "../../lib/api";
import { getState, livePosition, songPlaying } from "../../lib/store";
import type { Lyrics } from "../../lib/types";
import { useFrame } from "../../lib/frames";
import { tx } from "../../i18n";

export interface EditorProps {
  id: string;
  path: string;
  lyrics: Lyrics;
  /** How much later the song's words are shown (s). */
  delay: number;
  onDone: (saved: boolean) => void;
  /** Shown at the left of the foot. */
  children?: ReactNode;
}

/** Pauses at the end of the song: the next one would put the work on this
 *  one away. */
export function useStayOnSong() {
  useFrame(() => {
    const p = getState().player;
    if (p && songPlaying(p) && p.duration > 1 && livePosition() > p.duration - 0.4) api.transport("pause").catch(() => {});
  });
}

/** Scrolls a list so that its line `k` is in the middle. */
export function showLine(list: RefObject<HTMLElement | null>, k: number, behavior: ScrollBehavior = "smooth") {
  const box = list.current;
  const el = box?.children[k] as HTMLElement | undefined;
  if (box && el) box.scrollTo({ top: el.offsetTop - box.clientHeight / 2 + el.offsetHeight / 2, behavior });
}

/** The editor's last row: a hint, Cancel and Save. `more`: buttons before
 *  those two. */
export function EditFoot(props: {
  hint: ReactNode;
  saveTitle?: string;
  canSave?: boolean;
  onCancel: () => void;
  onSave: () => void;
  more?: ReactNode;
  children?: ReactNode;
}) {
  const { hint, saveTitle, canSave = true, onCancel, onSave, more, children } = props;
  return (
    <div className="row lyrics-edit-foot">
      {children}
      <span className="faint" style={{ marginInlineEnd: "auto", fontSize: 12 }}>
        {hint}
      </span>
      {more}
      <button className="btn small" onClick={onCancel}>{tx("Cancel")}</button>
      <button className="btn small primary" onClick={onSave} disabled={!canSave} title={saveTitle}>{tx("Save")}</button>
    </div>
  );
}
