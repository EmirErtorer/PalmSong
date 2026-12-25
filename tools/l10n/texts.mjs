// Finds every text of the app in the code: tx("..."), txc("about", "..."), txn(n, "one", "other"),
// rich("...") and alsoWords("..."), and what the engine says (src/i18n/rust.ts).
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { NOTES, noteFor } from "./notes.mjs";
import { keyOf } from "./po.mjs";

export const ROOT = path.resolve(import.meta.dirname, "../..");
export const PO = path.join(ROOT, "src/i18n/po");

// Vite brings the parser.
const vite = createRequire(createRequire(import.meta.url).resolve("vite"));
const { parseAst } = await import(pathToFileURL(vite.resolve("rolldown/parseAst")));

/** A file's text and its place in the app, the same on Windows. */
const read = (file) => fs.readFileSync(file, "utf8").replaceAll("\r\n", "\n");
const placeOf = (file) => path.relative(ROOT, file).replaceAll(path.sep, "/");

const files = (dir) =>
  fs
    .readdirSync(dir, { withFileTypes: true })
    .sort((a, b) => (a.name < b.name ? -1 : 1))
    .flatMap((e) => (e.isDirectory() ? (e.name === "dev" ? [] : files(path.join(dir, e.name))) : /\.tsx?$/.test(e.name) ? [path.join(dir, e.name)] : []));

/** The languages the app has, but English. */
export const languages = () => [...fs.readFileSync(path.join(ROOT, "src/i18n/languages.ts"), "utf8").matchAll(/code: "(\w+)", name: "([^"]+)"/g)].map((m) => ({ code: m[1], name: m[2] })).filter((l) => l.code !== "en");

const JSX_TEXT = /\p{L}{2}/u;
/** Said the same everywhere. */
const SAME = /^(PalmSong|Bluetooth|HI-HAT)$/;

/** What macOS shows when it asks whether PalmSong may hear other apps. */
export const plistText = () => fs.readFileSync(path.join(ROOT, "src-tauri/Info.plist"), "utf8").match(/NSAudioCaptureUsageDescription<\/key>\s*<string>([^<]+)/)[1];

/** Every text, in the order of the files, and what's wrong in the code. */
export function readTexts() {
  const found = new Map();
  const problems = [];
  const add = (e, ref) => {
    const k = keyOf(e);
    const old = found.get(k);
    if (!old) return void found.set(k, { ...e, refs: [ref], notes: [NOTES[k] ?? noteFor(ref, e.id)].filter(Boolean) });
    if (!old.refs.includes(ref)) old.refs.push(ref);
    if (e.plural && old.plural && e.plural !== old.plural) problems.push(`${ref}: “${e.id}” has two different plurals`);
    if (!!e.plural !== !!old.plural) problems.push(`${ref}: “${e.id}” is used with and without a number`);
  };
  for (const file of files(path.join(ROOT, "src"))) {
    const ref = placeOf(file);
    const code = read(file);
    const at = (n) => `${ref}:${code.slice(0, n.start).split("\n").length}`;
    if (ref.startsWith("src/i18n/") && !/native|rust/.test(ref)) continue;
    // A text, or the texts it can be: a ? "one" : "other".
    const strings = (n) => {
      if (n?.type === "Literal" && typeof n.value === "string") return [n.value];
      if (n?.type === "TemplateLiteral" && !n.expressions.length) return [n.quasis[0].value.cooked];
      if (n?.type === "ConditionalExpression") {
        const [a, b] = [strings(n.consequent), strings(n.alternate)];
        return a && b && [...a, ...b];
      }
      return null;
    };
    const visit = (n) => {
      if (Array.isArray(n)) return n.forEach(visit);
      if (!n || typeof n.type !== "string") return;
      if (n.type === "CallExpression" && n.callee.type === "Identifier") {
        const f = n.callee.name;
        const a = n.arguments;
        if (f === "tx" || f === "rich" || f === "alsoWords") {
          const all = strings(a[0]);
          if (all) all.forEach((id) => add({ ctx: null, id, plural: null }, ref));
          // alsoWords() hands its own argument on.
          else if (!(ref === "src/lib/commands.tsx" && a[0].name === "english")) problems.push(`${at(n)}: ${f}() needs the text itself, not a value`);
        } else if (f === "txc") {
          const [ctx, id] = [strings(a[0])?.[0], strings(a[1])?.[0]];
          if (ctx && id) add({ ctx, id, plural: null }, ref);
          else problems.push(`${at(n)}: txc() needs its two texts`);
        } else if (f === "txn") {
          const [id, plural] = [strings(a[1])?.[0], strings(a[2])?.[0]];
          if (id && plural) add({ ctx: null, id, plural }, ref);
          else problems.push(`${at(n)}: txn() needs its two texts`);
        }
      }
      // Text put straight on the page.
      if (n.type === "JSXText" && JSX_TEXT.test(n.value) && !SAME.test(n.value.trim())) problems.push(`${at(n)}: “${n.value.trim()}” isn't in tx()`);
      if (n.type === "JSXAttribute" && /^(title|aria-label|placeholder|label|sub|hint|alt)$/.test(n.name.name ?? n.name.namespace) && n.value?.type === "Literal" && JSX_TEXT.test(n.value.value))
        problems.push(`${at(n)}: “${n.value.value}” isn't in tx()`);
      if (n.type === "CallExpression" && n.callee.name === "toast" && strings(n.arguments[0])) problems.push(`${at(n)}: this message isn't in tx()`);
      if (n.type === "CallExpression" && n.callee.name === "toast" && n.arguments[0]?.type === "TemplateLiteral") problems.push(`${at(n)}: this message isn't in tx()`);
      if (n.type === "Property" && /^(label|name|about|what|sub|hint|title|text|yes|desc)$/.test(n.key.name ?? "") && !SAME.test(n.value.value ?? "") && /^\p{Lu}\p{Ll}+( [\p{L}\d]|$)|\p{Ll} \p{Ll}/u.test(strings(n.value)?.[0] ?? "") && !ALLOWED[ref]?.test(n.value.value))
        problems.push(`${at(n)}: “${n.value.value}” isn't in tx()`);
      for (const k in n) if (k !== "type" && typeof n[k] === "object") visit(n[k]);
    };
    visit(parseAst(code, { lang: file.endsWith("x") ? "tsx" : "ts" }, file).body);
    if (ref === "src/i18n/rust.ts") for (const m of code.matchAll(/^ {2}("(?:[^"\\]|\\.)*"),$/gm)) add({ ctx: null, id: JSON.parse(m[1]), plural: null }, ref);
  }
  add({ ctx: null, id: plistText(), plural: null }, "src-tauri/Info.plist");
  problems.push(...rustProblems([...found.values()].filter((e) => e.refs.includes("src/i18n/rust.ts")).map((e) => e.id)));
  for (const k of Object.keys(NOTES)) if (!found.has(k)) problems.push(`tools/l10n/notes.mjs: “${k}” isn't in the app`);
  return { entries: [...found.values()], problems };
}

/** Names that are the same in every language. */
const ALLOWED = {
  "src/lib/text.ts": /./,
  "src/views/SongControls.tsx": /^Spleeter$/,
};

/** A text without what differs: the names in {braces}. */
const shape = (s) => s.replace(/\{[^}]*\}/g, "{}");

/** The Rust messages people see that rust.ts misses, and those it has that Rust doesn't say. */
function rustProblems(known) {
  const rust = ["src-tauri/src", "crates/engine/src"].flatMap((d) => {
    const walk = (dir) => fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(dir, e.name)) : e.name.endsWith(".rs") ? [path.join(dir, e.name)] : []));
    return walk(path.join(ROOT, d));
  });
  const have = new Set(known.map(shape));
  const said = new Set();
  const out = [];
  for (const file of rust) {
    // Not what only the tests say.
    const code = read(file).split(/^#\[cfg\(test\)\]\s*mod /m)[0];
    for (const m of code.matchAll(/"((?:[^"\\\n]|\\.)*)"/g)) {
      const s = shape(m[1].replace(/\\"/g, '"'));
      said.add(s);
      const before = code.slice(Math.max(0, m.index - 60), m.index);
      const line = code.slice(code.lastIndexOf("\n", m.index) + 1, m.index).trimStart();
      // Whole sentences given back as an error reach the page.
      if (/^\p{Lu}.* .*\.$/u.test(s) && /(Err\(|ok_or\(|ok_or_else\(\|\| |map_err\(\|\w+\| |format!\(|bail!\(\s*)$/.test(before) && !line.startsWith("//") && !/log::\w+!\($/.test(before) && !have.has(s) && !NOT_SHOWN.has(s))
        out.push(`${placeOf(file)}: “${m[1]}” isn't in src/i18n/rust.ts`);
    }
  }
  for (const k of have) if (!said.has(k)) out.push(`src/i18n/rust.ts: “${k}” isn't said in the Rust code any more`);
  return out;
}

/** Rust sentences that people never see. */
const NOT_SHOWN = new Set(["Only Linux needs this.", "Copying is done by the window here."]);
