// `pnpm texts`: puts new and changed texts of the code into every file in src/i18n/po, ready to be
// translated, and takes out those that are gone. `pnpm texts:check` finds what's left to do.
import fs from "node:fs";
import path from "node:path";
import { formsOf, keyOf, parsePo, writePo } from "./po.mjs";
import { languages, PO, readTexts } from "./texts.mjs";

const { entries } = readTexts();
fs.mkdirSync(PO, { recursive: true });
for (const { code, name } of languages()) {
  const file = path.join(PO, `${code}.po`);
  const old = fs.existsSync(file) ? parsePo(fs.readFileSync(file, "utf8")) : null;
  const had = new Map(old?.entries.map((e) => [keyOf(e), e]) ?? []);
  const forms = formsOf(code).length;
  let left = 0;
  const all = entries.map((e) => {
    const was = had.get(keyOf(e));
    const n = e.plural ? forms : 1;
    const str = Array.from({ length: n }, (_, i) => (was && !!was.plural === !!e.plural ? (was.str[i] ?? "") : ""));
    // The one form changed, or both: the translation has to be looked at again.
    const fuzzy = !!was && (was.fuzzy || (was.plural ?? null) !== (e.plural ?? null));
    if (fuzzy || str.some((s) => !s)) left++;
    return { ...e, str, fuzzy };
  });
  const header = old?.header || `Language: ${code}\nX-Language-Name: ${name}\nMIME-Version: 1.0\nContent-Type: text/plain; charset=UTF-8\nContent-Transfer-Encoding: 8bit\n`;
  fs.writeFileSync(file, writePo(header, all));
  console.log(`${code}: ${all.length} texts${left ? `, ${left} to translate` : ""}`);
}
