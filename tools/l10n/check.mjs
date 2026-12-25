// `pnpm texts:check`: every text of the app is in every language, with the same {values} and <tags>
// as the English. The build and every push run it (package.json, .githooks/pre-push).
import fs from "node:fs";
import path from "node:path";
import { formsOf, keyOf, parsePo } from "./po.mjs";
import { languages, PO, readTexts } from "./texts.mjs";

const { entries, problems } = readTexts();
const only = process.argv[2];
const parts = (s) => (s.match(/\{\w+\}|<\/?\w+>/g) ?? []).sort().join(" ");
const names = (s) => new Set(s.match(/\{\w+\}/g) ?? []);

for (const { code } of languages()) {
  if (only && only !== code) continue;
  const file = path.join(PO, `${code}.po`);
  const say = (e, what) => problems.push(`${code}: ${what}: “${e.id}”`);
  if (!fs.existsSync(file)) {
    problems.push(`${code}: there's no file (run pnpm texts)`);
    continue;
  }
  let po;
  try {
    po = parsePo(fs.readFileSync(file, "utf8"));
  } catch (e) {
    problems.push(`${code}: ${e.message}`);
    continue;
  }
  const have = new Map(po.entries.map((e) => [keyOf(e), e]));
  if (have.size !== po.entries.length) problems.push(`${code}: a text is in the file twice`);
  for (const e of entries) {
    const t = have.get(keyOf(e));
    have.delete(keyOf(e));
    if (!t || (t.plural ?? null) !== (e.plural ?? null)) say(e, "missing (run pnpm texts, then translate it)");
    else if (t.fuzzy) say(e, "marked as fuzzy");
    else if (t.str.length !== (e.plural ? formsOf(code).length : 1) || t.str.some((s) => !s?.trim())) say(e, "not translated");
    else
      t.str.forEach((s) => {
        // A form for one can leave its number out.
        const same = e.plural ? [...names(s)].every((n) => names(e.id + e.plural).has(n)) && [...names(e.plural)].every((n) => n === "{n}" || names(s).has(n)) : parts(s) === parts(e.id);
        if (!same) say(e, `different {values} or <tags> in “${s}”`);
        if (s !== s.trim()) say(e, "a space at its start or end");
        if (/[—–] /.test(s) && !/[—–] /.test(e.id)) say(e, "a dash that isn't in the English");
      });
  }
  for (const e of have.values()) say(e, "not in the app any more (run pnpm texts)");
}
if (problems.length) {
  console.error(problems.slice(0, 200).join("\n"));
  console.error(`\n${problems.length} problem${problems.length === 1 ? "" : "s"} with the app's texts. How it works: tools/l10n/README.md`);
  process.exit(1);
}
console.log(`${entries.length} texts, all of them in ${only ?? `${languages().length} languages`}`);
