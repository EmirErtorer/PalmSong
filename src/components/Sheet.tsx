// Windows over the page. Escape and a click beside one close it.
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { IconX } from "./Icons";
import { tx } from "../i18n";

/** Escape closes it while it's open. */
function useEscape(open: boolean, onClose: () => void) {
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (!open) return;
    const esc = (e: KeyboardEvent) => e.key === "Escape" && close.current();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [open]);
}

/** How a sheet on an overlay comes and goes. */
export const rise = {
  initial: { opacity: 0, y: 16, scale: 0.98 },
  animate: { opacity: 1, y: 0, scale: 1 },
  exit: { opacity: 0, y: 10, scale: 0.98 },
  transition: { type: "spring", stiffness: 520, damping: 38 },
} as const;

/** The dimmed page under a sheet, fading in and out with it. `esc`: false
 *  when the sheet handles Escape itself. `beside`: false when a click beside it doesn't close it. */
export function Overlay(props: { open: boolean; onClose: () => void; esc?: boolean; beside?: boolean; className?: string; children: ReactNode }) {
  const { open, onClose, esc = true, beside = true, className = "", children } = props;
  useEscape(open && esc, onClose);
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className={`sheet-backdrop ${className}`}
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
          onMouseDown={(e) => beside && e.target === e.currentTarget && onClose()}
        >
          {children}
        </motion.div>
      )}
    </AnimatePresence>
  );
}

/** A sheet with a title and a close button. */
export function Sheet({ title, className = "", onClose, children }: { title: string; className?: string; onClose: () => void; children: ReactNode }) {
  useEscape(true, onClose);
  return createPortal(
    <div className="sheet-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className={`sheet ${className}`} role="dialog" aria-modal="true" aria-label={title}>
        <div className="row" style={{ gap: 10 }}>
          <h2 dir="auto" className="ellipsis" style={{ marginInlineEnd: "auto" }}>
            {title}
          </h2>
          <button className="icon-btn" onClick={onClose} title={tx("Close (Esc)")}>
            <IconX />
          </button>
        </div>
        {children}
      </div>
    </div>,
    document.body,
  );
}
