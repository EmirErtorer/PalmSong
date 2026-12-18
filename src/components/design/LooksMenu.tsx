// The looks people keep: which one is on, and making, naming and deleting them.
import { useRef, useState } from "react";
import { addLook, deleteLook, lookOn, looksOf, renameLook, wearLook } from "../../lib/looks";
import { askConfirm, useStore } from "../../lib/store";
import { useDismiss } from "../Controls";
import { IconCheck, IconPencil } from "../Icons";

export function LooksMenu() {
  const all = useStore(looksOf);
  const look = useStore(lookOn);
  const [open, setOpen] = useState(false);
  const [naming, setNaming] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useDismiss(open, () => setOpen(false), [ref]);
  const then = (f: () => void) => () => {
    setOpen(false);
    f();
  };
  const remove = async () => {
    const { id, name } = look;
    if (await askConfirm({ title: `Delete “${name}”?`, text: "Its colours and stickers go with it. Your pictures stay in the tray.", yes: "Delete", danger: true })) deleteLook(id);
  };
  if (naming) {
    const done = (name: string) => {
      setNaming(false);
      renameLook(look.id, name);
    };
    return (
      <input
        className="search"
        autoFocus
        aria-label="The look's name"
        defaultValue={look.name}
        maxLength={40}
        onFocus={(e) => e.target.select()}
        onBlur={(e) => done(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            e.stopPropagation();
            setNaming(false);
          }
        }}
      />
    );
  }
  return (
    <div className="menu-wrap" ref={ref}>
      <button className="btn" aria-expanded={open} onClick={() => setOpen(!open)} title="Your looks">
        <span className="ellipsis looks-name">{look.name}</span> ▾
      </button>
      {open && (
        <div className="menu right">
          <div className="menu-label">Looks</div>
          {all.looks.map((l) => (
            <button key={l.id} aria-pressed={l.id === look.id} onClick={then(() => wearLook(l.id))}>
              <IconCheck style={{ visibility: l.id === look.id ? "visible" : "hidden" }} />
              <span className="ellipsis">{l.name}</span>
            </button>
          ))}
          <span className="menu-sep" />
          <button onClick={then(() => addLook(false))}>New look</button>
          <button onClick={then(() => addLook(true))}>Copy this look</button>
          <button onClick={then(() => setNaming(true))}>
            Rename… <IconPencil className="menu-more" />
          </button>
          <button className="danger" disabled={all.looks.length < 2} onClick={then(remove)}>
            Delete…
          </button>
        </div>
      )}
    </div>
  );
}
