// A yes-or-no question over everything else (see askConfirm in the store).
import { motion } from "motion/react";
import { useEffect } from "react";
import { useStore } from "../lib/store";
import { Overlay, rise } from "./Sheet";
import { tx } from "../i18n";

export function ConfirmBox() {
  const q = useStore((s) => s.confirm);
  useEffect(() => {
    if (!q) return;
    const esc = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        q.answer(false);
      }
    };
    window.addEventListener("keydown", esc, true);
    return () => window.removeEventListener("keydown", esc, true);
  }, [q]);
  return (
    <Overlay open={!!q} esc={false} onClose={() => q?.answer(false)} className="confirm-backdrop">
      {q && (
        <motion.div
          className="sheet ask"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="confirm-title"
          aria-describedby="confirm-text"
          {...rise}
        >
          <h2 id="confirm-title">{q.title}</h2>
          <div className="muted" id="confirm-text">
            {q.text}
          </div>
          <div className="row" style={{ justifyContent: "flex-end" }}>
            <button className="btn" autoFocus onClick={() => q.answer(false)}>{tx("Cancel")}</button>
            <button className={q.danger ? "btn danger-solid" : "btn primary"} onClick={() => q.answer(true)}>
              {q.yes}
            </button>
          </div>
        </motion.div>
      )}
    </Overlay>
  );
}
