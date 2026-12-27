// The README's clips of the Feel page:  node tools/readme/feel.mjs <dir>  makes <dir>/song.gif and
// <dir>/score-glow.gif (see record.mjs).
import { open, wait } from "./record.mjs";

const { run, go, film, close } = await open(process.argv[2], "covers=1&prepared=1&nolyrics=1&captions=0&body=01", 9378);
await run(`import("/src/lib/store.ts").then((s) => s.setState({ view: "feel" }))`);
await wait(900);
await run(`document.querySelector(".lyrics button[title^=Hide]")?.click()`);
await go("Song");
await wait(1500);
await film("song", async () => {
  await wait(1100);
  for (const part of ["Bass", "Voice", "Drums", "All"]) {
    await go(part);
    await wait(1000);
  }
});
await go("Score");
await wait(1500);
await film("score-glow", async () => {
  await wait(2200);
  await go("Glow");
  await wait(2400);
  await go("Score");
});
close();
process.exit(0);
