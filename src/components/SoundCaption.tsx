// Sound captions: what happens in the song that the words don't say, written
// the way subtitles do ([beat drops], [fades out]), on the stage and in the
// player bar. The engine finds them (crates/engine/src/captions.rs); this
// only says them, at the right moment, each in its own way of moving.
import { AnimatePresence, motion, useReducedMotion, type TargetAndTransition } from "motion/react";
import { useRef, useState } from "react";
import { livePosition } from "../lib/store";
import type { Caption, Cue, Picture } from "../lib/types";
import { useFrame } from "./Controls";
import { MUSIC } from "./MusicScene";

/** Each cue's words and the part of the music it belongs to (its colour). */
export const CUES: Record<Cue, { text: string; part: keyof typeof MUSIC }> = {
  fadeIn: { text: "fades in", part: "inst" },
  fadeOut: { text: "fades out", part: "inst" },
  silence: { text: "silence", part: "text" },
  buildUp: { text: "building up", part: "bass" },
  drop: { text: "beat drops", part: "bass" },
  drumsIn: { text: "drums come in", part: "drums" },
  drumsOut: { text: "drums stop", part: "drums" },
  instrumental: { text: "instrumental", part: "inst" },
  solo: { text: "solo", part: "inst" },
  voiceAlone: { text: "voice alone", part: "voice" },
};

/** The caption showing at `t`, if any (captions are sorted and apart). */
export function captionAt(list: Caption[], t: number): Caption | null {
  let lo = 0;
  let hi = list.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (list[mid].start <= t) lo = mid + 1;
    else hi = mid;
  }
  const c = list[lo - 1];
  return c && t < c.end ? c : null;
}

/** The caption of this moment; the page redraws only when it changes. */
export function useCaption(picture: Picture | null): Caption | null {
  const [now, setNow] = useState<Caption | null>(null);
  const shown = useRef<Caption | null>(null);
  useFrame(() => {
    const c = picture?.captions?.length ? captionAt(picture.captions, livePosition()) : null;
    if (c !== shown.current) {
      shown.current = c;
      setNow(c);
    }
  });
  return now;
}

/** How each cue comes in: a fade fades, a drop lands, a build-up opens out. */
function entrance(cue: Cue): { initial: TargetAndTransition; animate: TargetAndTransition } {
  switch (cue) {
    case "fadeIn":
      return { initial: { opacity: 0 }, animate: { opacity: 1, transition: { duration: 1.6 } } };
    case "fadeOut":
      return { initial: { opacity: 1 }, animate: { opacity: [1, 1, 0.35], transition: { duration: 3, times: [0, 0.3, 1] } } };
    case "drop":
      return { initial: { opacity: 0, scale: 1.5, y: -6 }, animate: { opacity: 1, scale: 1, y: 0, transition: { type: "spring", stiffness: 520, damping: 16 } } };
    case "buildUp":
      return { initial: { opacity: 0, letterSpacing: "0em" }, animate: { opacity: 1, letterSpacing: "0.12em", transition: { duration: 2.4, ease: "easeIn" } } };
    case "silence":
      return { initial: { opacity: 0 }, animate: { opacity: 0.75, transition: { duration: 0.4 } } };
    default:
      return { initial: { opacity: 0, y: 6 }, animate: { opacity: 1, y: 0, transition: { duration: 0.25 } } };
  }
}

/** The caption of the moment. `stage`: over the stage, larger; `bar`: a
 * small one beside the song's title. */
export function SoundCaption({ picture, variant }: { picture: Picture | null; variant: "stage" | "bar" }) {
  const c = useCaption(picture);
  const still = useReducedMotion();
  return (
    <span className={`sound-caption-slot ${variant}`} aria-live="polite">
      <AnimatePresence>
        {c && (
          <motion.span
            key={`${c.cue}${c.start}`}
            className={`sound-caption ${variant} cue-${c.cue}`}
            style={{ "--cap": MUSIC[CUES[c.cue].part] } as React.CSSProperties}
            {...(still ? { initial: { opacity: 0 }, animate: { opacity: 1 } } : entrance(c.cue))}
            exit={{ opacity: 0, transition: { duration: 0.3 } }}
          >
            <i aria-hidden />[{CUES[c.cue].text}]
          </motion.span>
        )}
      </AnimatePresence>
    </span>
  );
}
