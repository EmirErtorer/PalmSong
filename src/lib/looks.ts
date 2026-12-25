// How the controller looks: its colours and stickers, with the light that goes with them. People
// can keep several looks; one is on. They're saved by the app (looks.rs), for every window.
import { api, on } from "./api";
import { getState, setState, subscribe, toast, updateSettings } from "./store";
import type { Settings } from "./types";
import { fromRust, tx } from "../i18n";

export type Side = "front" | "back";
/** A sticker's outline: its own, rounded corners, or a circle. */
export type Cut = "cut" | "rounded" | "circle";

export interface Sticker {
  id: string;
  /** A ready-made one ("made:heart"), or the name of a picture in the app's stickers folder. */
  art: string;
  side: Side;
  /** Where its middle lies on the controller, in millimetres (see skin.ts). */
  x: number;
  z: number;
  /** Its longest side (mm). */
  size: number;
  /** Turned clockwise, in degrees. */
  turn: number;
  cut: Cut;
  border: boolean;
}

/** Colours of one's own. */
export interface Paint {
  shell: string;
  centre: string;
  buttons: string;
  back: string;
}

type Light = Pick<Settings["lights"], "mode" | "color">;

export interface Look {
  id: string;
  name: string;
  /** "match" (the real controller's), a ready-made one's id, or one's own. */
  colour: string | Paint;
  stickers: Sticker[];
  /** The light it was last used with. */
  light?: Light | null;
}

export interface Looks {
  looks: Look[];
  /** The one that's on. */
  current: string;
  /** People's own pictures, for the sticker tray. */
  pictures: string[];
  /** The look last used with each controller. */
  controllers: Record<string, string>;
}

/** Stickers one look can have. */
export const MOST = 20;
/** One's own pictures the tray holds. */
export const TRAY = 100;
export const SMALLEST = 8;
export const BIGGEST = 70;

const PLAIN: Look = { id: "first", name: tx("My controller"), colour: "match", stickers: [] };
const START: Looks = { looks: [PLAIN], current: PLAIN.id, pictures: [], controllers: {} };

export const newId = () => Math.random().toString(36).slice(2, 10);

/** Always has a look that's on, whatever was in the file. */
function mend(l: Looks): Looks {
  const looks = l.looks.length ? l.looks : START.looks;
  return { ...l, looks, current: looks.some((x) => x.id === l.current) ? l.current : looks[0].id };
}

export const looksOf = (s = getState()): Looks => s.looks ?? START;
export const lookOn = (s = getState()): Look => {
  const l = looksOf(s);
  return l.looks.find((x) => x.id === l.current) ?? l.looks[0];
};

/** Where the app keeps the pictures. */
let folder = "";
export const pictureFile = (name: string) => (folder ? `${folder}/${name}` : name);

/** Loads the looks and follows what other windows do to them. */
export async function connectLooks() {
  const got = await api.looks();
  folder = got.folder;
  setState({ looks: mend(got.looks) });
  await on.looks((looks) => setState({ looks: mend(looks) }));
}

function save(looks: Looks) {
  setState({ looks });
  api.looksPut(looks).catch((e) => toast(fromRust(e), "error"));
}

/** What ⌘Z brings back: the looks as they were, while the Controller page is open. */
let undone: Look[] = [];
let done: Look[] = [];
export const canUndo = () => done.some((l) => l.id === lookOn().id);
export const canRedo = () => undone.some((l) => l.id === lookOn().id);
export const forgetSteps = () => void ((done = []), (undone = []));

function putLook(look: Look) {
  const all = looksOf();
  save({ ...all, looks: all.looks.map((l) => (l.id === look.id ? look : l)) });
}

/** Changes the look that's on. Each call is one step to undo. */
export function changeLook(f: (l: Look) => Look) {
  settleLook();
  const was = lookOn();
  const now = f(was);
  if (now === was) return;
  remember(was);
  putLook(now);
}

function remember(was: Look) {
  done = [...done.slice(-99), was];
  undone = [];
}

/** How the look was before `tryLook`, and when that counts as done. */
let before: Look | null = null;
let settling = 0;

/** Shows a change that's still going on, like a colour being picked: once it rests, it's saved as
 *  one step. */
export function tryLook(f: (l: Look) => Look) {
  before ??= lookOn();
  const now = f(lookOn());
  const all = looksOf();
  setState({ looks: { ...all, looks: all.looks.map((l) => (l.id === now.id ? now : l)) } });
  clearTimeout(settling);
  settling = window.setTimeout(settleLook, 400);
}

export function settleLook() {
  clearTimeout(settling);
  if (!before) return;
  remember(before);
  before = null;
  save(looksOf());
}

function step(from: () => Look[], to: () => Look[]): boolean {
  settleLook();
  const now = lookOn();
  const i = from().map((l) => l.id).lastIndexOf(now.id);
  if (i < 0) return false;
  const [was] = from().splice(i, 1);
  to().push(now);
  // Its name isn't part of what's undone.
  putLook({ ...was, name: now.name });
  return true;
}
export const undo = () => step(() => done, () => undone);
export const redo = () => step(() => undone, () => done);

/** Another look goes on, with its light; the one before keeps the light as it is now. */
export function wearLook(id: string) {
  settleLook();
  const all = looksOf();
  const next = all.looks.find((l) => l.id === id);
  if (!next || id === all.current) return;
  const lights = getState().settings?.lights;
  const light: Light | null = lights ? { mode: lights.mode, color: lights.color } : null;
  const controller = getState().device?.id;
  save({
    ...all,
    current: id,
    looks: all.looks.map((l) => (l.id === all.current ? { ...l, light } : l)),
    controllers: controller ? { ...all.controllers, [controller]: id } : all.controllers,
  });
  if (next.light) updateSettings((s) => ({ ...s, lights: { ...s.lights, ...next.light } }));
}

/** A name that isn't taken: "Night", "Night 2". */
export function freeName(name: string, except?: string): string {
  const taken = new Set(looksOf().looks.filter((l) => l.id !== except).map((l) => l.name));
  const stem = name.trim().replace(/ \d+$/, "") || tx("Look");
  if (name.trim() && !taken.has(name.trim())) return name.trim();
  for (let n = 2; ; n++) if (!taken.has(`${stem} ${n}`)) return `${stem} ${n}`;
}

/** A new look, plain or a copy of the one that's on, and puts it on. */
export function addLook(copy: boolean) {
  settleLook();
  const all = looksOf();
  const from = copy ? lookOn() : { ...PLAIN, name: tx("New look") };
  const look: Look = { ...from, id: newId(), light: null, name: freeName(from.name), stickers: from.stickers.map((s) => ({ ...s, id: newId() })) };
  save({ ...all, looks: [...all.looks, look] });
  wearLook(look.id);
}

export const renameLook = (id: string, name: string) => {
  const look = looksOf().looks.find((l) => l.id === id);
  if (look && name.trim() && name.trim() !== look.name) putLook({ ...look, name: freeName(name.slice(0, 40), id) });
};

/** Takes a look away; the one beside it goes on if it was. */
export function deleteLook(id: string) {
  const all = looksOf();
  const i = all.looks.findIndex((l) => l.id === id);
  if (i < 0 || all.looks.length < 2) return;
  if (id === all.current) wearLook(all.looks[i ? i - 1 : 1].id);
  const now = looksOf();
  save({
    ...now,
    looks: now.looks.filter((l) => l.id !== id),
    controllers: Object.fromEntries(Object.entries(now.controllers).filter(([, look]) => look !== id)),
  });
}

/** A picture joins or leaves the tray. One that's used in a look stays there. */
export const keepPicture = (name: string) => {
  const all = looksOf();
  save({ ...all, pictures: [name, ...all.pictures.filter((p) => p !== name)] });
};
export const dropPicture = (name: string) => {
  const all = looksOf();
  save({ ...all, pictures: all.pictures.filter((p) => p !== name) });
};

/** Puts on the look last used with a controller when that one connects. */
export function followController(): () => void {
  let seen: string | null = null;
  return subscribe(() => {
    const { device, looks } = getState();
    if (!looks) return;
    const id = device?.connected ? (device.id ?? null) : null;
    if (id === seen) return;
    seen = id;
    if (!id) return;
    const look = looks.controllers[id];
    if (look) wearLook(look);
    else save({ ...looks, controllers: { ...looks.controllers, [id]: looks.current } });
  });
}
