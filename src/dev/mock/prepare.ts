// Preparing songs, at a song every few seconds.
import { emit } from "@tauri-apps/api/event";
import type { PrepareStatus } from "../../lib/types";
import { library } from "./library";

export let prepare: PrepareStatus = { active: false, running: null, waiting: [], total: 0, done: 0, failed: 0, paused: false, problem: null, pace: null };
export const ready = library.slice(0, 1).map((t) => t.path);
let prepareTimer: number | undefined;
/** Works through these songs, in place of the list there was. */
export function simulatePrepare(paths: string[]) {
  const set = (p: Partial<PrepareStatus>) => {
    prepare = { ...prepare, ...p };
    emit("engine-event", { type: "prepare", status: prepare });
  };
  clearInterval(prepareTimer);
  if (!paths.length) return set({ active: false, running: null, waiting: [] });
  const done = prepare.active ? prepare.done : 0;
  set({ active: true, running: paths[0], waiting: paths.slice(1), total: done + paths.length, done });
  let progress = 0;
  prepareTimer = window.setInterval(() => {
    progress += 0.02;
    emit("engine-event", { type: "songProgress", path: prepare.running, stage: "separate", progress });
    if (progress < 1) return;
    progress = 0;
    ready.push(prepare.running!);
    emit("engine-event", { type: "songReady", path: prepare.running, summary: null });
    const [running = null, ...waiting] = prepare.waiting;
    set({ active: !!running, running, waiting, done: prepare.done + 1, pace: 0.35 });
    if (!running) clearInterval(prepareTimer);
  }, 120);
}
