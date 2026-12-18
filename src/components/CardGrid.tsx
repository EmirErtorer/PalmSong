// A grid of cards that are all the same height, such as albums. A long one only draws the rows
// on screen.
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useVisibleRows } from "../lib/useVisibleRows";

/** Below this many cards, all of them are drawn. */
const LONG = 60;

export function CardGrid<T>({ className, items, card }: { className: string; items: T[]; card: (x: T) => ReactNode }) {
  const grid = useRef<HTMLDivElement>(null);
  const long = items.length > LONG;
  // Measured from the page, so that the sizes are only in the styles.
  const [size, setSize] = useState({ columns: 1, row: 0 });
  useLayoutEffect(() => {
    const el = grid.current;
    if (!el || !long) return;
    const measure = () => {
      const css = getComputedStyle(el);
      const first = el.firstElementChild as HTMLElement | null;
      if (!first?.offsetHeight) return;
      const next = { columns: css.gridTemplateColumns.split(" ").length, row: first.offsetHeight + (parseFloat(css.rowGap) || 0) };
      setSize((s) => (s.columns === next.columns && s.row === next.row ? s : next));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [long]);
  const rows = Math.ceil(items.length / size.columns);
  const [from, to] = useVisibleRows(grid, rows, long ? size.row : 0, 2);
  if (!long) {
    return (
      <div className={className} ref={grid}>
        {items.map(card)}
      </div>
    );
  }
  // Until it's measured, enough to fill a screen.
  const [first, end] = size.row ? [from, to] : [0, LONG];
  return (
    <div className={className} ref={grid} style={size.row ? { paddingTop: first * size.row, paddingBottom: Math.max(0, rows - end) * size.row } : undefined}>
      {items.slice(first * size.columns, size.row ? end * size.columns : LONG).map(card)}
    </div>
  );
}
