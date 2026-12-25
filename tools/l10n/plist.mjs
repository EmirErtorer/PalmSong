// Writes what macOS itself shows for PalmSong (the question before it may hear other apps) in every
// language, where the bundler picks it up (src-tauri/tauri.conf.json, bundle.macOS.files).
import fs from "node:fs";
import path from "node:path";
import { parsePo } from "./po.mjs";
import { languages, PO, plistText, ROOT } from "./texts.mjs";

const quote = (s) => `"${s.replace(/[\\"]/g, "\\$&")}"`;
for (const { code } of [{ code: "en" }, ...languages()]) {
  const text = code === "en" ? plistText() : parsePo(fs.readFileSync(path.join(PO, `${code}.po`), "utf8")).entries.find((e) => e.id === plistText())?.str[0];
  const name = { zh_CN: "zh-Hans", pt_BR: "pt-BR" }[code] ?? code;
  const dir = path.join(ROOT, "target/native/languages", `${name}.lproj`);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "InfoPlist.strings"), `NSAudioCaptureUsageDescription = ${quote(text || plistText())};\n`);
}
