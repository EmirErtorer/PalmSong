// The README's themes clip:  node tools/readme/themes.mjs <dir>  makes <dir>/themes.gif (see record.mjs).
import { open, wait } from "./record.mjs";

const { run, go, film, close } = await open(process.argv[2], "covers=1&prepared=1&nolyrics=1&captions=0");
await run(`import("/src/lib/store.ts").then((s) => s.setState({ view: "settings" }))`);
await wait(600);
await go("Look");
await go("Cherry");
await wait(800);
await film("themes", async () => {
  await wait(500);
  for (const t of ["Sunset", "Palm", "Ocean", "Cover"]) {
    await go(t);
    await wait(850);
  }
  await wait(500);
  for (const i of [1, 2]) {
    await run(`song(${i})`);
    await wait(1700);
  }
  await go("Cherry");
  await wait(500);
});
close();
process.exit(0);
