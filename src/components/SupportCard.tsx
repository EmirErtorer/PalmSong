// Asks for a coffee or a star, in the corner by the Support button. Nothing waits for it.
import { AnimatePresence, motion } from "motion/react";
import { api } from "../lib/api";
import { toast, useStore } from "../lib/store";
import { answerSupport } from "../lib/support";
import { useDismiss } from "./Controls";
import { IconCup, IconStar, IconX } from "./Icons";
import { fromRust, tx } from "../i18n";

export function SupportCard() {
  const why = useStore((s) => s.support);
  const covered = useStore((s) => s.playing);
  const byHand = why === "button";
  useDismiss(byHand, () => answerSupport(false), [".support-card", ".nav-support"]);
  const go = (open: () => Promise<void>) =>
    open().then(
      () => answerSupport(true),
      (e) => toast(tx("Couldn't open your browser: {error}", { error: fromRust(e) }), "error"),
    );
  return (
    <AnimatePresence>
      {why && !covered && (
        <motion.aside
          className="support-card"
          aria-label={tx("Support PalmSong")}
          initial={{ opacity: 0, y: 14 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: 10 }}
          transition={{ duration: 0.22, ease: [0.3, 0, 0.2, 1] }}
        >
          <button className="icon-btn support-x" aria-label={tx("Close")} title={byHand ? tx("Close") : tx("Close and don't ask again")} onClick={() => answerSupport(!byHand)}>
            <IconX />
          </button>
          <h2>{tx("Enjoying PalmSong?")}</h2>
          <p>{tx("I make it on my own, and it's free. If it means something to you, a coffee or a star on GitHub helps a lot.")}</p>
          <div className="support-ways">
            <button className="btn primary" onClick={() => go(api.openSupport)}>
              <IconCup />{" "}{tx("Buy me a coffee")}</button>
            <button className="btn" onClick={() => go(api.openGithub)}>
              <IconStar />{" "}{tx("Star on GitHub")}</button>
          </div>
          {why === "first" && (
            <button className="support-later" onClick={() => answerSupport(false)}>{tx("Maybe later")}</button>
          )}
        </motion.aside>
      )}
    </AnimatePresence>
  );
}
