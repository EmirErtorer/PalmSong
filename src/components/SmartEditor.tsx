// The rules of a smart playlist: what each hand feels as five tiles, everything else a line each, and
// the order and length under them. What's picked is saved at once and the list below follows.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { AnimatePresence, motion } from "motion/react";
import { langName, useFacts, type FactsMap } from "../lib/facts";
import { genresOf, splitArtists, useMusic } from "../lib/music";
import { byHand, setSmart } from "../lib/playlists";
import { canFindAlike } from "../lib/alike";
import { CLOSE, fitting, formatsOf, HANDS, ideas, isWhole, LEVELS, levelName, levelsOf, numberOf, smartSongs, type Hand } from "../lib/smart";
import { prepareSongs, useStore } from "../lib/store";
import type { Playlist, Smart, SmartRule, Track } from "../lib/types";
import { Cover, Segmented, useDismiss } from "./Controls";
import { IconBolt, IconCheck, IconChevron, IconPlus, IconSearch, IconSpark, IconX } from "./Icons";
import { num, range, rtl, tx, txc, txn } from "../i18n";
import { rich } from "../i18n/rich";

/** Everything a line can be about, in the groups of the menu that adds one. */
const GROUPS: { name: string; kinds: { on: string; name: string; start?: Partial<SmartRule> }[] }[] = [
  {
    name: tx("Song details"),
    kinds: [
      { on: "genre", name: tx("Genre") },
      { on: "artist", name: tx("Artist") },
      { on: "year", name: tx("Year") },
      { on: "album", name: tx("Album") },
      { on: "title", name: tx("Title") },
      { on: "text", name: tx("Title, artist or album") },
      { on: "length", name: tx("Length") },
      { on: "format", name: tx("Sound quality") },
    ],
  },
  {
    name: tx("Music and lyrics"),
    kinds: [
      { on: "like", name: tx("Feels like a song") },
      { on: "tempo", name: tx("Tempo") },
      { on: "lang", name: tx("Language") },
      { on: "words", name: tx("Lyrics with a word") },
      { on: "lyrics", name: tx("Has lyrics") },
      { on: "translated", name: tx("Has a translation") },
    ],
  },
  {
    name: tx("You and your library"),
    kinds: [
      { on: "fav", name: tx("Favourite") },
      { on: "plays", name: tx("Times played") },
      { on: "played", name: tx("Last played"), start: { max: 30 } },
      { on: "added", name: tx("Last added"), start: { max: 25 } },
      { on: "ready", name: tx("Ready for Song mode") },
    ],
  },
];
const KINDS = new Map(GROUPS.flatMap((g) => g.kinds).map((k) => [k.on, k]));

const ORDERS: [string, string][] = [
  ["", tx("As in the library")],
  ["newest", tx("Added last first")],
  ["mixed", tx("Mixed, different each day")],
  ["closest", tx("Closest to the song")],
  ["calmFirst", tx("Calm to driving")],
  ["tempoUp", tx("Slow to fast")],
  ["tempoDown", tx("Fast to slow")],
  ["most", tx("Most played first")],
  ["least", tx("Least played first")],
  ["longAgo", tx("Not played for longest first")],
  ["yearDown", tx("Newest year first")],
  ["yearUp", tx("Oldest year first")],
  ["title", tx("Title, A to Z")],
  ["artist", tx("Artist, A to Z")],
];

const TILE: Record<Hand, { where: string; name: string }> = {
  bass: { where: tx("Left hand"), name: tx("Bass") },
  voice: { where: tx("Right hand"), name: tx("Voice") },
  drums: { where: tx("Both hands"), name: tx("Drums") },
  shape: { where: tx("The whole song"), name: tx("Shape") },
  feel: { where: tx("The whole song"), name: txc("mood of a song", "Feel") },
};

/** A tile's picture at a level (0 to 2): the bass as a wave, the voice as a ribbon that comes and
 *  goes, a mark for each drum hit, the song's loudness, and a pulse. */
function Drawing({ what, level }: { what: Hand; level: number }) {
  const d = useMemo(() => {
    const W = 240;
    const line = (y: (x: number) => number, step = 2) => {
      let s = "";
      for (let x = 0; x <= W * 2; x += step) s += `${s ? "L" : "M"}${x} ${y(x).toFixed(1)}`;
      return s;
    };
    const turn = (x: number, times: number) => Math.sin((x / W) * Math.PI * 2 * times);
    if (what === "bass") return line((x) => 22 + [3, 8, 16][level] * turn(x, 4) * (0.75 + 0.25 * turn(x, 1)));
    if (what === "voice") return line((x) => 22 - 9 * turn(x, 2) - 4 * turn(x, 5));
    if (what === "drums") {
      const each = [80, 30, 12][level];
      let s = "";
      for (let x = each / 2, i = 0; x < W * 2; x += each, i++) {
        const h = i % 2 ? 9 : 16;
        s += `M${x} ${22 - h}V${22 + h}`;
      }
      return s;
    }
    if (what === "shape") {
      const loud = (x: number) => {
        const at = (x % W) / W;
        if (level === 0) return 12;
        if (level === 1) return 10 + 5 * Math.sin(at * Math.PI * 4);
        return 2 + 17 * at ** 2.2 * (at > 0.96 ? (1 - at) / 0.04 : 1);
      };
      return `M0 40${line((x) => 40 - loud(x) * 1.8).replace("M", "L")}L${W * 2} 40Z`;
    }
    return line((x) => {
      const at = ((x * [2, 4, 8][level]) / W) % 1;
      const beat = at < 0.12 ? -Math.sin((at / 0.12) * Math.PI) : at < 0.3 ? 0.4 * Math.sin(((at - 0.12) / 0.18) * Math.PI) : 0;
      return 24 + beat * [7, 12, 18][level];
    });
  }, [what, level]);
  return (
    <svg className="hand-drawing" viewBox="0 0 150 44" preserveAspectRatio="none" aria-hidden>
      <path className={`of-${what}`} d={d} vectorEffect="non-scaling-stroke" strokeDasharray={what === "voice" && level < 2 ? ["8 72", "44 36"][level] : undefined} />
    </svg>
  );
}

function HandTile({ what, chosen, counts, onChange }: { what: Hand; chosen: string[]; counts: Record<string, number>; onChange: (levels: string[]) => void }) {
  const [over, setOver] = useState<string | null>(null);
  const levels = LEVELS[what];
  const shown = over ?? chosen[chosen.length - 1] ?? levels[1];
  return (
    <div className={`hand-tile of-${what} ${chosen.length ? "on" : ""}`} role="group" aria-label={`${TILE[what].name}, ${TILE[what].where}`}>
      <div className="hand-tile-head">
        <b>{TILE[what].name}</b>
        <span>{TILE[what].where}</span>
      </div>
      <Drawing what={what} level={levels.indexOf(shown)} />
      <div className="hand-levels">
        {levels.map((l) => {
          const on = chosen.includes(l);
          return (
            <button
              key={l}
              className={on ? "on" : ""}
              aria-pressed={on}
              title={txn(counts[l] ?? 0, "{n} song", "{n} songs")}
              onMouseEnter={() => setOver(l)}
              onMouseLeave={() => setOver(null)}
              onClick={() => onChange(levels.filter((x) => (x === l ? !on : chosen.includes(x))))}
            >
              {levelName(what, l)}
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** Brings an opened menu into sight where the page has to be scrolled for it. */
const intoSight = (el: HTMLElement | null) => el?.scrollIntoView({ block: "nearest" });

interface Option {
  value: string;
  label: string;
  sub?: string;
  n?: number;
  cover?: string | null;
}

/** A button that opens a list to pick from, with a search box once it's long. */
function Picker({ label, start, options, chosen, single, onPick, free }: { label: ReactNode; start?: boolean; options: Option[]; chosen: string[]; single?: boolean; onPick: (value: string) => void; free?: { say: (q: string) => string; pick: (q: string) => void } }) {
  const [open, setOpen] = useState(!!start);
  const [q, setQ] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  const close = () => (setOpen(false), setQ(""));
  useDismiss(open, close, [ref]);
  const find = q.trim().toLowerCase();
  const found = options.filter((o) => !find || `${o.label} ${o.sub ?? ""}`.toLowerCase().includes(find));
  const has = new Set(chosen.map((c) => c.toLowerCase()));
  return (
    <div className="menu-wrap" ref={ref}>
      <button className="smart-add-value" aria-expanded={open} onClick={() => (open ? close() : setOpen(true))}>
        {label}
      </button>
      {open && (
        <div className="menu left smart-menu" ref={intoSight}>
          {(options.length > 8 || free) && (
            <label className="smart-menu-search">
              <IconSearch />
              <input autoFocus value={q} placeholder={tx("Search")} onChange={(e) => setQ(e.target.value)} />
            </label>
          )}
          <div className="smart-menu-list">
            {free && find && (
              <button onClick={() => (free.pick(q.trim()), close())}>
                <span className="ellipsis">{free.say(q.trim())}</span>
              </button>
            )}
            {found.slice(0, 150).map((o) => {
              const on = has.has(o.value.toLowerCase());
              return (
                <button key={o.value} aria-pressed={on} onClick={() => (onPick(o.value), single && close())}>
                  {o.cover !== undefined && <Cover path={o.cover} size={28} />}
                  <span className="smart-option">
                    <span dir="auto" className="ellipsis">{o.label}</span>
                    {o.sub && <span dir="auto" className="faint ellipsis">{o.sub}</span>}
                  </span>
                  {on ? <IconCheck /> : o.n != null && <span className="faint tabular">{num(o.n)}</span>}
                </button>
              );
            })}
            {!found.length && !free && <div className="faint smart-menu-none">{tx("Nothing found")}</div>}
          </div>
        </div>
      )}
    </div>
  );
}

/** Two knobs over a drawing of how the library's songs are spread. At an end there's no limit. */
function Range({ on, rule, songs, facts, onChange }: { on: string; rule: SmartRule; songs: Track[]; facts: FactsMap; onChange: (r: Partial<SmartRule>) => void }) {
  const { min, max, step, bars } = useMemo(() => {
    const values = songs.map((t) => numberOf(on, t, facts[t.path])).filter((v): v is number => v != null);
    const now = new Date().getFullYear();
    const [min, max, step] =
      on === "tempo"
        ? [50, 200, 1]
        : on === "length"
          ? [0, 12, 0.5]
          : on === "plays"
            ? [0, Math.max(10, Math.min(50, Math.max(0, ...values)))]
            : [Math.min(now - 10, ...values.filter((v) => v > 1900)), now, 1];
    const n = Math.min(48, Math.round((max - min) / (step ?? 1)) + 1);
    const bars = Array<number>(n).fill(0);
    for (const v of values) bars[Math.min(n - 1, Math.max(0, Math.round(((v - min) / (max - min)) * (n - 1))))]++;
    return { min, max, step: step ?? 1, bars };
  }, [on, songs, facts]);
  const rail = useRef<HTMLDivElement>(null);
  const [held, setHeld] = useState<0 | 1 | null>(null);
  const low = Math.min(max, Math.max(min, rule.min ?? min));
  const high = Math.max(min, Math.min(max, rule.max ?? max));
  const at = (v: number) => (v - min) / (max - min);
  const put = (knob: 0 | 1, v: number) => {
    const to = Math.min(knob ? max : high, Math.max(knob ? low : min, Math.round(v / step) * step));
    onChange(knob ? { max: to >= max ? null : to } : { min: to <= min ? null : to });
  };
  const from = (x: number) => {
    const r = rail.current!.getBoundingClientRect();
    return min + Math.min(1, Math.max(0, (rtl ? r.right - x : x - r.left) / r.width)) * (max - min);
  };
  const say = (v: number, open: boolean) => {
    const plus = open && v === max && on !== "year" ? "+" : "";
    if (on === "tempo") return `${v}${plus} BPM`;
    if (on === "length") return `${Math.floor(v)}:${v % 1 ? "30" : "00"}${plus}`;
    return on === "year" ? String(v) : `${num(v)}${plus}`;
  };
  const top = Math.max(1, ...bars);
  const label = KINDS.get(on)!.name;
  return (
    <div className="smart-range">
      <span className="tabular">{say(low, false)}</span>
      <div
        className="smart-range-track"
        ref={rail}
        onPointerDown={(e) => {
          const v = from(e.clientX);
          const knob = v < low ? 0 : v > high ? 1 : Math.abs(v - low) < Math.abs(v - high) ? 0 : 1;
          e.currentTarget.setPointerCapture(e.pointerId);
          setHeld(knob);
          put(knob, v);
        }}
        onPointerMove={(e) => held != null && put(held, from(e.clientX))}
        onPointerUp={() => setHeld(null)}
        onPointerCancel={() => setHeld(null)}
      >
        <div className="smart-bars" aria-hidden>
          {bars.map((n, i) => {
            const v = min + (i / (bars.length - 1)) * (max - min);
            return <i key={i} className={v >= low - step / 2 && v <= high + step / 2 ? "in" : ""} style={{ height: `${n ? 8 + 92 * Math.sqrt(n / top) : 0}%` }} />;
          })}
        </div>
        <div className="slider-rail" />
        <div className="slider-fill" style={{ left: `${at(low) * 100}%`, width: `${(at(high) - at(low)) * 100}%` }} />
        {([low, high] as const).map((v, i) => (
          <div
            key={i}
            className="slider-thumb"
            style={{ left: `${at(v) * 100}%` }}
            role="slider"
            tabIndex={0}
            aria-label={`${label}, ${i ? tx("highest") : tx("lowest")}`}
            aria-valuemin={i ? low : min}
            aria-valuemax={i ? max : high}
            aria-valuenow={v}
            aria-valuetext={say(v, !!i)}
            onKeyDown={(e) => {
              const d = { ArrowLeft: rtl ? 1 : -1, ArrowDown: -1, ArrowRight: rtl ? -1 : 1, ArrowUp: 1 }[e.key];
              if (!d) return;
              e.preventDefault();
              put(i as 0 | 1, v + d * step);
            }}
          />
        ))}
      </div>
      <span className="tabular">{say(high, true)}</span>
    </div>
  );
}

function NumberBox({ value, onChange, label }: { value: number; onChange: (n: number) => void; label: string }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  return (
    <input
      className="pl-num"
      type="number"
      min={1}
      max={9999}
      aria-label={label}
      value={text}
      onChange={(e) => {
        setText(e.target.value);
        const n = Math.round(Number(e.target.value));
        if (n >= 1) onChange(Math.min(9999, n));
      }}
      onBlur={() => setText(String(value))}
    />
  );
}

/** How often each value comes up, the most common first. */
function tally(values: Iterable<string>, label: (v: string) => string = (v) => v): Option[] {
  const count = new Map<string, { value: string; n: number }>();
  for (const v of values) {
    const k = v.toLowerCase();
    const c = count.get(k);
    if (c) c.n++;
    else count.set(k, { value: v, n: 1 });
  }
  return [...count.values()].sort((a, b) => b.n - a.n || a.value.localeCompare(b.value)).map((c) => ({ ...c, label: label(c.value) }));
}

const FORMATS: Record<string, string> = { lossless: tx("Lossless"), hires: tx("Better than CD"), compressed: tx("Compressed, such as MP3") };

function optionsOf(on: string, songs: Track[], facts: FactsMap): Option[] {
  if (on === "genre") return tally(songs.flatMap(genresOf));
  if (on === "artist") return tally(songs.flatMap((t) => splitArtists(t.artist ?? "")));
  if (on === "lang") return tally(songs.flatMap((t) => facts[t.path]?.lang ?? []), langName);
  if (on === "format") return tally(songs.flatMap(formatsOf), (v) => FORMATS[v]);
  if (on === "like") return songs.filter(canFindAlike).map((t) => ({ value: t.id, label: t.title, sub: t.artist ?? undefined, cover: t.cover }));
  return [];
}

/** One line: what it's about, whether it is or isn't, and its values. */
function Line({ rule, fresh, songs, facts, onChange, onRemove }: { rule: SmartRule; fresh: boolean; songs: Track[]; facts: FactsMap; onChange: (r: Partial<SmartRule>) => void; onRemove: () => void }) {
  const { on } = rule;
  const chosen = rule.any ?? [];
  const texty = ["title", "album", "text", "words"].includes(on);
  const picky = ["genre", "artist", "lang", "format"].includes(on);
  const options = useMemo(() => optionsOf(on, songs, facts), [on, songs, facts]);
  const labels = new Map(options.map((o) => [o.value.toLowerCase(), o.label]));
  const labelOf = (v: string) => labels.get(v.toLowerCase()) ?? (on === "lang" ? langName(v) : (FORMATS[v] ?? v));
  const flip = (v: string) => onChange({ any: chosen.some((c) => c.toLowerCase() === v.toLowerCase()) ? chosen.filter((c) => c.toLowerCase() !== v.toLowerCase()) : [...chosen, v] });
  const seed = on === "like" ? songs.find((t) => t.id === chosen[0]) : null;
  const words = on === "played" ? [tx("in the last"), tx("not in the last")] : texty ? [txc("rule: a text", "has"), txc("rule: a text", "doesn't have")] : picky ? [txc("rule: a value", "is"), txc("rule: a value", "isn't")] : [tx("Yes"), tx("No")];
  const flips = texty || picky || ["fav", "ready", "lyrics", "translated", "played"].includes(on);
  return (
    <motion.div className="smart-line" layout="position" initial={{ opacity: 0, y: -6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, transition: { duration: 0.12 } }}>
      <span className="smart-line-name">{KINDS.get(on)?.name ?? on}</span>
      <div className="smart-line-values">
        {flips && (
          <button className={`smart-not ${rule.not ? "on" : ""}`} aria-pressed={!!rule.not} title={tx("Click to change")} onClick={() => onChange({ not: !rule.not })}>
            {words[rule.not ? 1 : 0]}
          </button>
        )}
        {texty && <TextBox value={rule.text ?? ""} onChange={(text) => onChange({ text })} label={KINDS.get(on)?.name ?? ""} />}
        {picky && (
          <>
            {rule.text && (
              <button className="smart-value" title={tx("Remove")} onClick={() => onChange({ text: "" })}>
                {tx("with “{text}”", { text: rule.text })}
                <IconX />
              </button>
            )}
            {chosen.map((v) => (
              <button key={v} className="smart-value" title={tx("Remove")} onClick={() => flip(v)}>
                {labelOf(v)}
                <IconX />
              </button>
            ))}
            <Picker
              label={
                <>
                  <IconPlus /> {chosen.length || rule.text ? tx("or") : tx("Choose")}
                </>
              }
              options={options}
              start={fresh}
              chosen={chosen}
              onPick={flip}
              free={on === "artist" ? { say: (q) => tx("Any name with “{text}”", { text: q }), pick: (text) => onChange({ text }) } : undefined}
            />
          </>
        )}
        {["year", "length", "tempo", "plays"].includes(on) && <Range on={on} rule={rule} songs={songs} facts={facts} onChange={onChange} />}
        {on === "played" && rich("<n></n> days", { n: () => <NumberBox label={tx("Days")} value={rule.max ?? 30} onChange={(max) => onChange({ max })} /> })}
        {on === "added" && rich("The last <n></n> songs", { n: () => <NumberBox label={tx("Songs")} value={rule.max ?? 25} onChange={(max) => onChange({ max })} /> })}
        {on === "like" && (
          <>
            <Picker
              label={
                seed ? (
                  <>
                    <Cover path={seed.cover} size={22} /> <span dir="auto" className="ellipsis">{seed.title}</span>
                  </>
                ) : (
                  <>
                    <IconPlus /> {chosen.length ? tx("That song is gone. Choose another") : tx("Choose a song")}
                  </>
                )
              }
              options={options}
              start={fresh}
              chosen={chosen}
              single
              onPick={(id) => onChange({ any: [id] })}
            />
            {seed && (
              <Segmented
                id="smart-close"
                label={tx("How close")}
                value={String(rule.max ?? CLOSE.near)}
                options={[
                  { value: String(CLOSE.near), label: tx("Very close") },
                  { value: String(CLOSE.around), label: txc("how close", "Close") },
                  { value: String(CLOSE.far), label: tx("Roughly") },
                ]}
                onChange={(v) => onChange({ max: Number(v) })}
              />
            )}
          </>
        )}
      </div>
      <button className="icon-btn small" title={tx("Remove this rule")} aria-label={tx("Remove this rule")} onClick={onRemove}>
        <IconX />
      </button>
    </motion.div>
  );
}

function TextBox({ value, onChange, label }: { value: string; onChange: (s: string) => void; label: string }) {
  const [text, setText] = useState(value);
  return (
    <input
      className="search"
      autoFocus={!value}
      aria-label={label}
      placeholder={tx("any text")}
      value={text}
      onChange={(e) => {
        setText(e.target.value);
        onChange(e.target.value);
      }}
    />
  );
}

/** The rules shown as buttons; the others are behind More. */
const FIRST = ["genre", "artist", "year", "tempo", "lang", "like", "played", "fav"];
/** The ones that narrow a text down can be there more than once. */
const OFTEN = ["title", "album", "text", "words", "genre", "artist"];

function AddLine({ rules, onAdd }: { rules: SmartRule[]; onAdd: (r: SmartRule) => void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useDismiss(open, () => setOpen(false), [ref]);
  // Opens towards the middle of the window.
  const inRightHalf = (ref.current?.getBoundingClientRect().left ?? 0) > window.innerWidth / 2;
  const toStart = inRightHalf !== rtl;
  const free = (on: string) => OFTEN.includes(on) || !rules.some((r) => r.on === on);
  const add = (on: string) => {
    onAdd({ on, ...KINDS.get(on)!.start });
    setOpen(false);
  };
  return (
    <div className="smart-add" role="group" aria-label={tx("Add a rule")}>
      {FIRST.filter(free).map((on) => (
        <button key={on} className="smart-chip" onClick={() => add(on)}>
          <IconPlus /> {KINDS.get(on)!.name}
        </button>
      ))}
      <div className="menu-wrap" ref={ref}>
        <button className="smart-chip more" aria-expanded={open} onClick={() => setOpen(!open)}>
          {txc("more rules", "More…")}
        </button>
        {open && (
          <div className={`menu smart-kinds ${toStart ? "right" : "left"}`} ref={intoSight}>
            {GROUPS.map((g) => (
              <div key={g.name}>
                <div className="kicker-sm">{g.name}</div>
                {g.kinds
                  .filter((k) => !FIRST.includes(k.on))
                  .map((k) => (
                    <button key={k.on} disabled={!free(k.on)} onClick={() => add(k.on)}>
                      {k.name}
                    </button>
                  ))}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

function Ideas({ onPick }: { onPick: (name: string, s: Smart) => void }) {
  const library = useStore((s) => s.library);
  const prepared = useStore((s) => s.prepared);
  const facts = useFacts();
  const found = useMemo(
    () =>
      ideas(library)
        .map((i) => ({ ...i, songs: smartSongs(i.smart, library, prepared) }))
        .filter((i) => i.songs.length),
    [library, prepared, facts],
  );
  // Buttons at the ends move the row where there's more of it.
  const row = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState({ before: false, after: false });
  const look = () => {
    const r = row.current;
    // Right to left, it counts down from 0.
    const gone = Math.abs(r?.scrollLeft ?? 0);
    if (r) setMore({ before: gone > 4, after: gone + r.clientWidth < r.scrollWidth - 4 });
  };
  useEffect(() => {
    look();
    const watch = new ResizeObserver(look);
    if (row.current) watch.observe(row.current);
    return () => watch.disconnect();
  }, [found]);
  const move = (by: number) => row.current?.scrollBy({ left: (rtl ? -by : by) * row.current.clientWidth * 0.7, behavior: "smooth" });
  if (!found.length) return null;
  return (
    <div className={`smart-ideas ${more.before ? "before" : ""} ${more.after ? "after" : ""}`}>
      <div className="smart-ideas-row" ref={row} onScroll={look}>
        {found.map((i) => (
          <button key={i.id} className={`smart-idea of-${i.id}`} title={i.about} onClick={() => onPick(i.name, i.smart)}>
            <Cover path={i.songs.find((t) => t.cover)?.cover} size={32} />
            <b>{i.name}</b>
            <span className="tabular">{num(i.songs.length)}</span>
          </button>
        ))}
      </div>
      {more.before && (
        <button className="icon-btn small smart-ideas-move back" title={tx("Back")} aria-label={tx("Back")} onClick={() => move(-1)}>
          <IconChevron />
        </button>
      )}
      {more.after && (
        <button className="icon-btn small smart-ideas-move" title={tx("More ideas")} aria-label={tx("More ideas")} onClick={() => move(1)}>
          <IconChevron />
        </button>
      )}
    </div>
  );
}

/** What a closed editor says of its rules. */
function inShort(s: Smart, songs: Track[]): string {
  const say = (r: SmartRule) => {
    if ((HANDS as readonly string[]).includes(r.on)) return `${TILE[r.on as Hand].name}: ${(r.any ?? []).map((l) => levelName(r.on as Hand, l)).join(", ")}`;
    const name = KINDS.get(r.on)?.name ?? "";
    if (r.on === "like") return `${name}: ${songs.find((t) => t.id === r.any?.[0])?.title ?? "?"}`;
    if (r.on === "lang") return `${name}: ${(r.any ?? []).map(langName).join(", ")}`;
    if (r.on === "format") return `${name}: ${(r.any ?? []).map((v) => FORMATS[v] ?? v).join(", ")}`;
    const values = [r.text && `“${r.text}”`, ...(r.any ?? [])].filter(Boolean).join(", ");
    if (values) return `${name}: ${values}`;
    if (["year", "tempo", "length", "plays"].includes(r.on)) return `${name}: ${r.min == null ? `≤ ${r.max}` : r.max == null ? `≥ ${r.min}` : r.min === r.max ? r.min : range(r.min, r.max)}`;
    if (r.on === "played") return `${r.not ? tx("not in the last") : tx("in the last")} ${tx("{n} days", { n: r.max ?? 30 })}`;
    if (r.on === "added") return `${name}: ${r.max ?? 25}`;
    return r.not ? `${name}: ${tx("No")}` : name;
  };
  return s.rules.filter(isWhole).map(say).join(" · ");
}

export function SmartEditor({ p }: { p: Playlist }) {
  useMusic();
  const facts = useFacts();
  const library = useStore((s) => s.library);
  const prepared = useStore((s) => s.prepared);
  const [s, setS] = useState<Smart>(p.smart!);
  // The latest, for changes that come before the page is drawn again.
  const now = useRef(s);
  const [open, setOpen] = useState(!p.smart!.rules.length);
  // The rule just added, whose choices open by themselves.
  const [fresh, setFresh] = useState(-1);
  const [showIdeas, setShowIdeas] = useState(!p.smart!.rules.length);
  // Saved a moment after the last change, or when the page goes.
  const save = useRef<{ timer: number; run: () => void } | null>(null);
  const flush = () => {
    if (!save.current) return;
    clearTimeout(save.current.timer);
    const { run } = save.current;
    save.current = null;
    run();
  };
  useEffect(() => flush, []);
  const latest = useRef(p);
  latest.current = p;
  const change = (next: Smart, name?: string) => {
    setS(next);
    now.current = next;
    if (save.current) clearTimeout(save.current.timer);
    const run = () => setSmart(latest.current, next, name ?? latest.current.name);
    save.current = { run, timer: window.setTimeout(flush, 180) };
    if (name) flush();
  };
  const songs = useMemo(() => library.filter((t) => !t.error), [library]);
  const { maybe } = useMemo(() => fitting(s, library, prepared), [s, library, prepared, facts]);
  const counts = useMemo(() => {
    const out = Object.fromEntries(HANDS.map((h) => [h, {}])) as Record<Hand, Record<string, number>>;
    for (const t of songs) for (const h of HANDS) for (const l of levelsOf(facts[t.path], h) ?? []) out[h][l] = (out[h][l] ?? 0) + 1;
    return out;
  }, [songs, facts]);
  const setRules = (of: (rules: SmartRule[]) => SmartRule[]) => {
    const s = now.current;
    const rules = of(s.rules);
    const order = s.order === "closest" && !rules.some((r) => r.on === "like") ? "" : s.order;
    change({ ...s, rules, order });
  };
  const setHand = (on: Hand, any: string[]) => {
    setFresh(-1);
    setShowIdeas(false);
    setRules((rules) => {
      if (!any.length) return rules.filter((r) => r.on !== on);
      return rules.some((r) => r.on === on) ? rules.map((r) => (r.on === on ? { ...r, any } : r)) : [...rules, { on, any }];
    });
  };
  const lines = s.rules.map((r, i) => ({ r, i })).filter(({ r }) => !(HANDS as readonly string[]).includes(r.on));
  const like = s.rules.some((r) => r.on === "like");
  const found = smartSongs(s, library, prepared).length;
  const more = byHand({ ...p, smart: s }, library, prepared).size;

  if (!open)
    return (
      <button className="smart-short" onClick={() => setOpen(true)}>
        <IconSpark />
        <span className="ellipsis">{inShort(s, library) || tx("Every song")}</span>
        <span className="link">{tx("Change the rules")}</span>
      </button>
    );
  return (
    <section className="smart card">
      <div className="smart-top">
        <div className="smart-found">
          <motion.b key={found} initial={{ opacity: 0.3, y: -4 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.18 }}>
            {num(found)}
          </motion.b>
          <span>{txn(found, "song fits", "songs fit")}</span>
          {more > 0 && <span className="muted">{tx("+ {n} added by hand", { n: num(more) })}</span>}
        </div>
        <div className="smart-end">
          <label>
            <span className="muted">{tx("Order")}</span>
            <select value={s.order ?? ""} onChange={(e) => change({ ...s, order: e.target.value })}>
              {ORDERS.filter(([v]) => v !== "closest" || like).map(([v, name]) => (
                <option key={v} value={v}>
                  {name}
                </option>
              ))}
            </select>
          </label>
          <div className="smart-limit">
            <span className="muted">{tx("Length")}</span>
            <select
              aria-label={tx("Length")}
              value={!s.limit ? "" : s.limit.minutes ? "minutes" : "songs"}
              onChange={(e) => change({ ...s, limit: e.target.value ? { n: e.target.value === "minutes" ? 60 : 25, minutes: e.target.value === "minutes" } : null })}
            >
              <option value="">{tx("Every song that fits")}</option>
              <option value="songs">{tx("A number of songs")}</option>
              <option value="minutes">{tx("Minutes of music")}</option>
            </select>
            {s.limit && <NumberBox label={s.limit.minutes ? tx("Minutes") : tx("Songs")} value={s.limit.n} onChange={(n) => change({ ...s, limit: { ...s.limit!, n } })} />}
          </div>
        </div>
        <div className="smart-top-end">
          <button className={`btn ghost ${showIdeas ? "on" : ""}`} aria-expanded={showIdeas} onClick={() => setShowIdeas(!showIdeas)}>
            <IconSpark /> {tx("Ideas")}
          </button>
          {s.rules.length > 0 && (
            <button className="btn" onClick={() => (flush(), setOpen(false))}>
              {tx("Done")}
            </button>
          )}
        </div>
      </div>

      <AnimatePresence initial={false}>
        {showIdeas && (
          <motion.div key="ideas" className="smart-fold" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.22 }}>
            <Ideas
              onPick={(name, smart) => {
                change(smart, !p.smart?.rules.length || ideas(library).some((i) => i.name === p.name) ? name : undefined);
                setShowIdeas(false);
              }}
            />
          </motion.div>
        )}
      </AnimatePresence>

      <div className="smart-head">
        <h3 className="smart-title">{tx("Rules")}</h3>
        {s.rules.length > 1 && (
          <div className="smart-match">
            <span className="muted">{tx("Songs must match")}</span>
            <Segmented
              id="smart-either"
              label={tx("Songs must match")}
              value={s.either ? "either" : "all"}
              options={[
                { value: "all", label: tx("Every rule") },
                { value: "either", label: tx("At least one") },
              ]}
              onChange={(v) => change({ ...s, either: v === "either" })}
            />
          </div>
        )}
      </div>
      <div className="smart-lines">
        <AnimatePresence initial={false}>
          {lines.map(({ r, i }) => (
            <Line key={`${r.on}${lines.filter((l) => l.r.on === r.on && l.i < i).length}`} rule={r} fresh={i === fresh} songs={songs} facts={facts} onChange={(x) => setRules((rules) => rules.map((o, k) => (k === i ? { ...o, ...x } : o)))} onRemove={() => (setFresh(-1), setRules((rules) => rules.filter((_, k) => k !== i)))} />
          ))}
        </AnimatePresence>
        <AddLine
          rules={s.rules}
          onAdd={(r) => {
            const rules = [...s.rules, r];
            setFresh(rules.length - 1);
            setShowIdeas(false);
            change({ ...s, rules, order: r.on === "like" && !s.order ? "closest" : s.order });
          }}
        />
      </div>

      <h3 className="smart-title">{tx("What your hands feel")}</h3>
      <div className="hand-tiles">
        {HANDS.map((h) => (
          <HandTile key={h} what={h} chosen={s.rules.find((r) => r.on === h)?.any ?? []} counts={counts[h]} onChange={(any) => setHand(h, any)} />
        ))}
      </div>
      {maybe.length > 0 && (
        <div className="smart-maybe">
          <span className="muted">{txn(maybe.length, "{n} more song might fit. PalmSong knows once it's prepared.", "{n} more songs might fit. PalmSong knows once they're prepared.")}</span>
          <PrepareMaybe songs={maybe} />
        </div>
      )}
    </section>
  );
}

function PrepareMaybe({ songs }: { songs: Track[] }) {
  const busy = useStore((s) => !!s.prepare?.active || !!s.prepareLater);
  if (busy) return <span className="faint">{tx("Preparing songs. The list grows as they finish.")}</span>;
  return (
    <button className="btn small" onClick={() => prepareSongs(songs.map((t) => t.id))}>
      <IconBolt /> {txn(songs.length, "Prepare it", "Prepare them")}
    </button>
  );
}

