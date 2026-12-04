// Small things over any page: what the controller just changed, and the
// question before the lightbar may flash.
import { AnimatePresence, motion } from "motion/react";
import { useEffect } from "react";
import { setState, updateSettings, useStore } from "../lib/store";

/** For a moment after a button on the controller changed something. */
export function Hud() {
  const hud = useStore((s) => s.hud);
  return (
    <div className="hud-place" role="status">
      <AnimatePresence>
        {hud && (
          <motion.div className="hud" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.14 }}>
            <span className="hud-text">{hud.text}</span>
            {hud.value != null && (
              <>
                <div className="progress">
                  <div className="progress-fill" style={{ width: `${hud.value * 100}%` }} />
                </div>
                <span className="tabular">{Math.round(hud.value * 100)}%</span>
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

const setFlash = (on: boolean) => updateSettings((x) => ({ ...x, lights: { ...x.lights, flash_on_beats: on } }));

/** The switch for flashes. Turning them on asks first. */
export const switchFlash = (on: boolean) => (on ? setState({ askFlash: true }) : setFlash(false));

export function FlashWarning() {
  const open = useStore((s) => s.askFlash);
  const close = (on: boolean) => {
    if (on) setFlash(true);
    setState({ askFlash: false });
  };
  useEffect(() => {
    if (!open) return;
    const esc = (e: KeyboardEvent) => e.key === "Escape" && close(false);
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [open]);
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="sheet-backdrop"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
          onMouseDown={(e) => e.target === e.currentTarget && close(false)}
        >
          <div className="sheet ask" role="alertdialog" aria-modal="true" aria-labelledby="flash-title" aria-describedby="flash-text">
            <h2 id="flash-title">Flashing light can cause seizures</h2>
            <div className="muted" id="flash-text">
              The controller's lightbar will flash white on every beat, often more than twice a second, and on hits in the game. In people with
              photosensitive epilepsy, flashing light can trigger a seizure. Keep it off if that could be you or someone who can see the controller.
            </div>
            <div className="row" style={{ justifyContent: "flex-end" }}>
              <button className="btn" onClick={() => close(true)}>
                Turn on flashes
              </button>
              <button className="btn primary" autoFocus onClick={() => close(false)}>
                Keep it off
              </button>
            </div>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
