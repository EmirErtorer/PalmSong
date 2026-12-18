// A window over the page, with a title and a close button. Escape and a
// click beside it close it.
import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { IconX } from "./Icons";

export function Sheet({ title, className = "", onClose, children }: { title: string; className?: string; onClose: () => void; children: ReactNode }) {
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const esc = (e: KeyboardEvent) => e.key === "Escape" && close.current();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, []);
  return createPortal(
    <div className="sheet-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className={`sheet ${className}`} role="dialog" aria-modal="true" aria-label={title}>
        <div className="row" style={{ gap: 10 }}>
          <h2 className="ellipsis" style={{ marginRight: "auto" }}>
            {title}
          </h2>
          <button className="icon-btn" onClick={onClose} title="Close (Esc)">
            <IconX />
          </button>
        </div>
        {children}
      </div>
    </div>,
    document.body,
  );
}
