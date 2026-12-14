// A yes-or-no question over everything else (see askConfirm in the store).
import { AnimatePresence, motion } from "motion/react";
import { useEffect } from "react";
import { useStore } from "../lib/store";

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
    <AnimatePresence>
      {q && (
        <motion.div
          className="sheet-backdrop confirm-backdrop"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.12 }}
          onMouseDown={(e) => e.target === e.currentTarget && q.answer(false)}
        >
          <motion.div
            className="sheet ask"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="confirm-title"
            aria-describedby="confirm-text"
            initial={{ opacity: 0, y: 10, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.98 }}
            transition={{ type: "spring", stiffness: 520, damping: 38 }}
          >
            <h2 id="confirm-title">{q.title}</h2>
            <div className="muted" id="confirm-text">
              {q.text}
            </div>
            <div className="row" style={{ justifyContent: "flex-end" }}>
              <button className="btn" autoFocus onClick={() => q.answer(false)}>
                Cancel
              </button>
              <button className={q.danger ? "btn danger-solid" : "btn primary"} onClick={() => q.answer(true)}>
                {q.yes}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
