// Reads and writes the .po files in src/i18n/po. Used by the build (vite.config.ts), sync.mjs and
// check.mjs.

/** Between a text's context and the text itself in a key, as gettext does it. */
export const CONTEXT = "\u0004";

/** The plural forms a language's msgstr[0], msgstr[1]... stand for, in Intl.PluralRules' names. */
export const FORMS = { ja: ["other"], ko: ["other"], zh_CN: ["other"], pl: ["one", "few", "many"], ru: ["one", "few", "many"], ar: ["zero", "one", "two", "few", "many", "other"] };
export const formsOf = (code) => FORMS[code] ?? ["one", "other"];

const unquote = (s) => JSON.parse(s.trim());

/** @returns {{ header: string, entries: { ctx: string|null, id: string, plural: string|null, str: string[], notes: string[], refs: string[], fuzzy: boolean }[] }} */
export function parsePo(text) {
  const entries = [];
  let header = "";
  for (const block of text.replace(/\r/g, "").split(/\n\s*\n/)) {
    const e = { ctx: null, id: "", plural: null, str: [], notes: [], refs: [], fuzzy: false };
    let add = null;
    let any = false;
    for (const line of block.split("\n")) {
      if (line.startsWith("#~") || !line.trim()) continue;
      if (line.startsWith("#.")) e.notes.push(line.slice(3));
      else if (line.startsWith("#:")) e.refs.push(line.slice(3));
      else if (line.startsWith("#,")) e.fuzzy = line.includes("fuzzy");
      else if (line.startsWith("#")) continue;
      else {
        const m = line.match(/^(msgctxt|msgid_plural|msgid|msgstr(?:\[(\d)\])?)\s+(".*")\s*$/);
        const more = line.match(/^\s*(".*")\s*$/);
        if (m) {
          any = true;
          const s = unquote(m[3]);
          if (m[1] === "msgctxt") (e.ctx = s), (add = (x) => (e.ctx += x));
          else if (m[1] === "msgid") (e.id = s), (add = (x) => (e.id += x));
          else if (m[1] === "msgid_plural") (e.plural = s), (add = (x) => (e.plural += x));
          else {
            const n = Number(m[2] ?? 0);
            e.str[n] = s;
            add = (x) => (e.str[n] += x);
          }
        } else if (more && add) add(unquote(more[1]));
        else throw new Error(`Can't read this line: ${line}`);
      }
    }
    if (!any) continue;
    if (e.id === "") header = e.str[0] ?? "";
    else entries.push(e);
  }
  return { header, entries };
}

export const keyOf = (e) => (e.ctx ? e.ctx + CONTEXT : "") + e.id;

export function writePo(header, entries) {
  const q = (s) => JSON.stringify(s);
  const head = `msgid ""\nmsgstr ""\n${header.replace(/\n$/, "").split("\n").map((l) => q(l + "\n")).join("\n")}\n`;
  return [
    head,
    ...entries.map((e) =>
      [
        ...e.notes.map((n) => `#. ${n}`),
        ...e.refs.map((r) => `#: ${r}`),
        ...(e.fuzzy ? ["#, fuzzy"] : []),
        ...(e.ctx ? [`msgctxt ${q(e.ctx)}`] : []),
        `msgid ${q(e.id)}`,
        ...(e.plural ? [`msgid_plural ${q(e.plural)}`, ...e.str.map((s, i) => `msgstr[${i}] ${q(s)}`)] : [`msgstr ${q(e.str[0] ?? "")}`]),
        "",
      ].join("\n"),
    ),
  ].join("\n");
}

/** What the app loads: the finished texts only, so an unfinished one shows in English. */
export function catalogue(text) {
  const out = {};
  for (const e of parsePo(text).entries) {
    if (e.fuzzy || !e.str.length || e.str.some((s) => !s)) continue;
    out[keyOf(e)] = e.plural ? e.str : e.str[0];
  }
  return out;
}

/** Turns an imported .po file into the texts in it. */
export const poFiles = () => ({
  name: "po-files",
  transform(code, id) {
    if (id.split("?")[0].endsWith(".po")) return { code: `export default ${JSON.stringify(catalogue(code))}`, map: null, moduleType: "js" };
  },
});
