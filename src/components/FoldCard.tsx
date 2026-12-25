// A card of the side column on Feel. Its heading folds it up, which is remembered; what was changed
// in it can go back to the default from there too.
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState, type ReactNode } from "react";
import { useHidden } from "./Controls";
import { IconChevron, IconRefresh, IconUndo } from "./Icons";

type Values = Record<string, number | boolean | string>;

/** What a card changes: how it is, how it comes, and how to set it. */
export interface Resets<T extends Values = Values> {
  now: T;
  usual: T;
  set: (values: T) => void;
}

/** The part of `from` with these names, to reset. */
export function pick<T extends object, K extends keyof T>(from: T, ...names: K[]) {
  return Object.fromEntries(names.map((n) => [n, from[n]])) as Pick<T, K>;
}

const differs = (a: Values, b: Values) =>
  Object.keys(b).some((k) => {
    const [x, y] = [a[k], b[k]];
    return typeof x === "number" && typeof y === "number" ? Math.abs(x - y) > 0.004 : x !== y;
  });

const UNDO_MS = 6000;

function ResetButton<T extends Values>({ card, resets }: { card: string; resets: Resets<T> }) {
  const [before, setBefore] = useState<T | null>(null);
  const changed = differs(resets.now, resets.usual);
  useEffect(() => {
    if (!before) return;
    const t = setTimeout(() => setBefore(null), UNDO_MS);
    return () => clearTimeout(t);
  }, [before]);
  const undo = !changed && before;
  if (!changed && !before) return null;
  return (
    <button
      className="fold-reset"
      title={undo ? "Bring back what you had" : `Set ${card} back to the default`}
      onClick={() => {
        setBefore(undo ? null : resets.now);
        resets.set(undo ? undo : resets.usual);
      }}
    >
      {undo ? <IconUndo /> : <IconRefresh />}
      {undo ? "Undo" : "Reset"}
    </button>
  );
}

export function FoldCard<T extends Values>(props: {
  /** Remembers whether it's folded. */
  id: string;
  title: string;
  /** What's worth knowing while it's folded. */
  summary?: ReactNode;
  /** Beside the title while it's open. */
  badge?: ReactNode;
  resets?: Resets<T>;
  children: ReactNode;
}) {
  const { id, title, summary, badge, resets, children } = props;
  const [folded, toggle] = useHidden(`palmsong.${id}Hidden`);
  return (
    <section className={`card fold ${folded ? "folded" : ""}`}>
      <div className="fold-head">
        <button className="fold-toggle" onClick={toggle} aria-expanded={!folded} title={folded ? "Open" : "Fold up"}>
          <h3>{title}</h3>
          <span className="fold-arrow">
            <IconChevron />
          </span>
        </button>
        <div className="fold-extra">
          {folded ? summary && <span className="fold-summary">{summary}</span> : badge}
          {!folded && resets && <ResetButton card={title} resets={resets} />}
        </div>
      </div>
      <AnimatePresence initial={false}>
        {!folded && (
          <motion.div
            className="fold-body"
            initial={{ height: 0, opacity: 0, overflow: "hidden" }}
            animate={{ height: "auto", opacity: 1, transitionEnd: { overflow: "visible" } }}
            exit={{ height: 0, opacity: 0, overflow: "hidden" }}
            transition={{ duration: 0.2, ease: [0.3, 0, 0.2, 1] }}
          >
            <div className="fold-inside">{children}</div>
          </motion.div>
        )}
      </AnimatePresence>
    </section>
  );
}
