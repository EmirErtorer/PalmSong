// Records the README's themes clip from the page in a browser of its own, so no window opens.
//   pnpm dev   (in another terminal)
//   node tools/readme/themes.mjs <dir>
// Writes <dir>/themes.gif. Needs Google Chrome, ffmpeg and gifski. Songs and covers are made up.
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";

const dir = `${process.argv[2]}/themes`;
rmSync(dir, { recursive: true, force: true });
mkdirSync(`${dir}/raw`, { recursive: true });
const chrome = spawn("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", ["--headless=new", "--remote-debugging-port=9377", `--user-data-dir=${dir}/chrome`, "--force-dark-mode", "about:blank"], { stdio: "ignore" });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let page;
for (let i = 0; i < 50 && !page; i++) {
  await wait(200);
  page = await fetch("http://127.0.0.1:9377/json").then((r) => r.json()).then((l) => l.find((t) => t.type === "page")).catch(() => null);
}
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let n = 0;
const waiting = new Map();
const frames = [];
const send = (method, params = {}) => new Promise((r) => (waiting.set(++n, r), ws.send(JSON.stringify({ id: n, method, params }))));
ws.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  if (m.id) return waiting.get(m.id)?.(m.result);
  if (m.method !== "Page.screencastFrame") return;
  const file = `${dir}/raw/${String(frames.length).padStart(4, "0")}.jpg`;
  writeFileSync(file, Buffer.from(m.params.data, "base64"));
  frames.push({ file, at: m.params.metadata.timestamp });
  send("Page.screencastFrameAck", { sessionId: m.params.sessionId });
};
const run = async (expression) => {
  const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails).slice(0, 600));
  return r.result.value;
};

await send("Page.enable");
await send("Emulation.setDeviceMetricsOverride", { width: 1240, height: 768, deviceScaleFactor: 1, mobile: false });
await send("Page.navigate", { url: "http://localhost:1420/?covers=1&prepared=1&nolyrics=1&captions=0" });
await wait(3500);
await run(`(async () => {
  const { library } = await import("/src/dev/mock/library.ts");
  const { setState } = await import("/src/lib/store.ts");
  const art = (a, b, c) => "data:image/svg+xml," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="' + a + '"/><stop offset="1" stop-color="' + b + '"/></linearGradient></defs><rect width="20" height="20" fill="url(#g)"/><circle cx="10" cy="10" r="4.6" fill="' + c + '"/><path d="M0 15q5-3 10 0t10 0v5H0z" fill="' + b + '"/></svg>');
  const songs = [["Harbour Lights", art("#0b3a5e", "#0f766e", "#5eead4")], ["Morning Light", art("#f59e0b", "#b91c1c", "#fde68a")], ["Afterglow", art("#4c1d95", "#be185d", "#f9a8d4")]];
  window.song = (i) => { library[0] = { ...library[0], id: "c" + i, path: "/music/c" + i + ".flac", title: songs[i][0], artist: "Lena Hart", cover: songs[i][1] }; };
  window.song(0);
  setState({ view: "settings" });
  const c = document.createElement("div");
  c.innerHTML = '<svg width="22" height="22" viewBox="0 0 22 22"><path d="M3 2v15l4-4 3 6 3-1-3-6h6z" fill="#fff" stroke="#000"/></svg>';
  c.style.cssText = "position:fixed;left:0;top:0;z-index:99999;pointer-events:none;transition:transform .45s ease;transform:translate(560px,520px)";
  document.body.append(c);
  window.go = async (name) => {
    const b = [...document.querySelectorAll("button.theme, [role=tab], .tabs button, button")].find((x) => x.textContent.trim().replace("Default", "") === name);
    if (!b) throw new Error("no button " + name + ": " + [...document.querySelectorAll("button")].map((x) => x.textContent).join("|"));
    const r = b.getBoundingClientRect();
    c.style.transform = "translate(" + (r.x + r.width / 2) + "px," + (r.y + r.height / 2) + "px)";
    await new Promise((d) => setTimeout(d, 480));
    b.click();
  };
})()`);
await wait(600);
await run(`go("Look")`);
await run(`go("Cherry")`);
await wait(800);
await send("Page.startScreencast", { format: "jpeg", quality: 95 });
const began = Date.now() / 1000;
await wait(500);
for (const t of ["Sunset", "Palm", "Ocean", "Cover"]) {
  await run(`go("${t}")`);
  await wait(850);
}
await wait(500);
for (const i of [1, 2]) {
  await run(`song(${i})`);
  await wait(1700);
}
await run(`go("Cherry")`);
await wait(500);
const ended = Date.now() / 1000;
await send("Page.stopScreencast");
chrome.kill();

const FPS = 20;
mkdirSync(`${dir}/png`);
let k = 0;
let list = "";
for (let t = began; t < ended; t += 1 / FPS) {
  while (k + 1 < frames.length && frames[k + 1].at <= t) k++;
  list += `file '${frames[k].file}'\nduration ${1 / FPS}\n`;
}
writeFileSync(`${dir}/list.txt`, list);
execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", `${dir}/list.txt`, "-r", `${FPS}`, "-vf", "scale=720:-2:flags=lanczos", `${dir}/png/%04d.png`]);
execFileSync("sh", ["-c", `gifski --quiet --fps ${FPS} --width 720 --quality 85 -o "${dir}/../themes.gif" "${dir}"/png/*.png`]);
console.log(frames.length, "frames caught,", (ended - began).toFixed(1), "s");
process.exit(0);
