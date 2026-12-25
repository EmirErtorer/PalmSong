// Collects the licences of everything inside PalmSong into public/licences.txt, which the app shows
// in Settings. `pnpm build` runs it; with --if-missing (`pnpm dev`) only when there's no file yet.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const OUT = join(root, "public/licences.txt");
if (process.argv.includes("--if-missing") && existsSync(OUT)) process.exit(0);

const MIT = (who) => `MIT License

Copyright (c) ${who}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES
OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;

const clean = (s) => s.replace(/\r\n?/g, "\n").replace(/[ \t]+$/gm, "").replace(/^\n+|\s+$/g, "");

/** The licence files in a package's folder. hidapi can be used under its BSD licence, so only that. */
function files(dir, name) {
  const at = name === "hidapi" ? [dir, join(dir, "etc/hidapi")] : name === "whisper-rs-sys" ? [dir, join(dir, "whisper.cpp")] : [dir];
  return at.flatMap((d) =>
    (existsSync(d) ? readdirSync(d, { withFileTypes: true }) : [])
      .filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|unlicense)/i.test(f.name) && !/gpl/i.test(f.name) && !/\.(rs|html|json|toml|spdx)$/i.test(f.name))
      .map((f) => clean(readFileSync(join(d, f.name), "utf8"))),
  );
}

/** The Rust packages that end up in the programs, for the system being built. */
function crates() {
  const host = /host: (\S+)/.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))[1];
  const target = process.env.TAURI_ENV_TARGET_TRIPLE || host;
  // A universal Mac build has the same packages as either half.
  const triple = target.startsWith("universal") ? host : target;
  const meta = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", triple], { cwd: root, encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "ignore"] }));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const todo = meta.packages.filter((p) => p.name === "palmsong" || p.name === "palmsong-gpu").map((p) => p.id);
  const seen = new Set(todo);
  while (todo.length) {
    for (const d of nodes.get(todo.pop()).deps) {
      if (!seen.has(d.pkg) && d.dep_kinds.some((k) => k.kind === null)) {
        seen.add(d.pkg);
        todo.push(d.pkg);
      }
    }
  }
  return meta.packages
    .filter((p) => p.source && seen.has(p.id))
    .map((p) => ({ name: p.name, version: p.version, licence: p.license ?? "see its text", page: p.repository ?? `https://crates.io/crates/${p.name}`, who: p.authors.join(", "), texts: files(dirname(p.manifest_path), p.name) }));
}

/** The JavaScript packages in the pages, with what they need themselves. */
function modules() {
  const found = new Map();
  const add = (name, from) => {
    const dir = [join(from, "node_modules", name), join(dirname(from), name), join(dirname(dirname(from)), name), join(root, "node_modules/.pnpm/node_modules", name), join(root, "node_modules", name)].find((d) => existsSync(join(d, "package.json")));
    if (!dir) throw `${name} isn't installed: run pnpm install`;
    if (found.has(name)) return;
    const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    const page = typeof p.repository === "string" ? p.repository : p.repository?.url;
    found.set(name, { name, version: p.version, licence: p.license, page: (page ?? `https://www.npmjs.com/package/${name}`).replace(/^git\+|\.git$/g, ""), who: typeof p.author === "string" ? p.author : (p.author?.name ?? ""), texts: files(dir, name) });
    for (const d of Object.keys(p.dependencies ?? {})) add(d, dir);
  };
  for (const d of Object.keys(JSON.parse(readFileSync(join(root, "package.json"), "utf8")).dependencies)) add(d, root);
  return [...found.values()];
}

const parts = [
  ...crates(),
  ...modules(),
  { name: "ONNX Runtime", version: "", licence: "MIT", page: "https://github.com/microsoft/onnxruntime (the parts in it: ThirdPartyNotices.txt there)", who: "", texts: [clean(MIT("Microsoft Corporation"))] },
].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));

// Where a package can be used under MIT or another licence, PalmSong takes MIT.
for (const p of parts) {
  const mit = p.texts.filter((t) => /Permission is hereby granted/.test(t));
  if (mit.length && /MIT/.test(p.licence) && !/ AND /.test(p.licence)) p.texts = mit;
}

// Each text once, with the names of all that use it.
const texts = new Map();
for (const p of parts) {
  // Some packages only name their licence.
  const own = p.texts.length ? p.texts : /MIT/.test(p.licence) ? [clean(MIT(p.who || `the authors of ${p.name}`))] : [];
  if (!own.length && !/MPL|Apache|Unicode|Zlib|CDLA|BSD|ISC|CC0|Unlicense/.test(p.licence)) throw `${p.name} ${p.version}: no text for its licence (${p.licence})`;
  for (const t of own) texts.set(t, [...(texts.get(t) ?? []), `${p.name} ${p.version}`.trim()]);
}
const line = "-".repeat(80);
const out = [
  "PalmSong is free software under the GNU General Public License, version 3 or later. Its code is at https://github.com/EmirErtorer/PalmSong. The licence's full text is at the end.",
  "The 3D controller is based on \"Playstation 5 Dualsense\" by AHarmlessPotato, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/).",
  "How PalmSong talks to the controller follows dualsensectl by nowrep (https://github.com/nowrep/dualsensectl) and Linux's hid-playstation driver, Copyright (c) 2020 Sony Interactive Entertainment. Both are under the GNU GPL, version 2 or later.",
  `These are inside PalmSong too. The code of each, unchanged, is on its page.\n\n${parts.map((p) => `${p.name} ${p.version}`.trim() + ` (${p.licence})\n  ${p.page}`).join("\n")}`,
  ...[...texts].map(([t, who]) => `${line}\n${who.join(", ")}\n${line}\n\n${t}`),
  `${line}\nPalmSong\n${line}\n\n${clean(readFileSync(join(root, "LICENSE"), "utf8"))}`,
].join("\n\n");
writeFileSync(OUT, out + "\n");
const bare = parts.filter((p) => !p.texts.length).map((p) => `${p.name} (${p.licence})`);
console.log(`licences of ${parts.length} packages, ${Math.round(out.length / 1024)} KB`);
if (bare.length && process.argv.includes("--list")) console.log("without a text of their own:", bare.join(", "));
