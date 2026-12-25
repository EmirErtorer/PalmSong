// Texts with something in the middle that isn't text: a word in bold, a key, a clock. The parts are
// tags in the text, so a translation can put them in its own order:
// rich("Hold <key>Create</key>", { key: (s) => <Key>{s}</Key> }).
import { Fragment, type ReactNode } from "react";
import { tx } from ".";

export type Tags = Record<string, (inside: string) => ReactNode>;

export function rich(text: string, tags: Tags, vars?: Parameters<typeof tx>[1]): ReactNode {
  const parts = tx(text, vars).split(/<(\w+)>([\s\S]*?)<\/\1>/);
  return parts.map((s, i) => {
    if (i % 3 === 0) return s;
    if (i % 3 === 1) return <Fragment key={i}>{tags[s]?.(parts[i + 1]) ?? parts[i + 1]}</Fragment>;
    return null;
  });
}
