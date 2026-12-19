// The highlight that shows what the controller would press, and the things it can be on. The
// buttons move it (`pad.ts`), and so does a finger on the touchpad (`touch.ts`).
import { getState, type ViewId } from "./store";

const PRESSABLE = 'button, a[href], input, select, textarea, [role="button"], [role="slider"], [data-pad]';

/** What can lie over the page, the topmost first. While one is open the highlight stays in it. */
const LAYERS = [".confirm-backdrop", ".menu", ".sheet-backdrop", ".stage-cover", ".queue-panel"];

const MARK = "data-pad-on";

export let at: HTMLElement | null = null;
/** Where it was, for when its element goes away. */
let place: DOMRect | null = null;
/** Where it was on the page while something lies over it. */
let onPage: HTMLElement | null = null;
export let shown = false;

/** The open thing on top, or the window itself. */
export function layer(): HTMLElement {
  for (const l of LAYERS) {
    // A menu opened from a menu comes after it.
    const open = [...document.querySelectorAll<HTMLElement>(l)].filter(visible).pop();
    if (open) return open;
  }
  return document.querySelector<HTMLElement>(".app")!;
}

function visible(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  return r.width > 2 && r.height > 2 && getComputedStyle(el).visibility !== "hidden";
}

export function choices(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(PRESSABLE)].filter(
    (el) => !(el as HTMLButtonElement).disabled && !el.closest("[inert]") && (el.tabIndex >= 0 || el.dataset.pad) && visible(el),
  );
}

/** The row a button is on, if the row can be chosen too. */
export const rowOf = (el: HTMLElement) => el.parentElement?.closest<HTMLElement>('[data-pad="row"], [role="button"]') ?? null;

export function scroller(el: HTMLElement): HTMLElement | null {
  let p = el.parentElement;
  while (p && !(p.scrollHeight > p.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(p).overflowY))) p = p.parentElement;
  return p;
}

/** The list the highlight is in, or else the page. */
export function list(): HTMLElement {
  const root = layer();
  return (at && root.contains(at) && scroller(at)) || root.querySelector<HTMLElement>(".view") || root;
}

/** Whether it's on the screen, and not scrolled out of its list. */
export function inSight(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  const s = scroller(el)?.getBoundingClientRect();
  const [top, bottom] = [Math.max(0, s?.top ?? 0), Math.min(innerHeight, s?.bottom ?? innerHeight)];
  return r.bottom > top + 4 && r.top < bottom - 4;
}

/** Where it counts as being: a switch belongs to the whole line it's on. */
export const areaOf = (el: HTMLElement) => ((el.getAttribute("role") === "switch" && el.closest(".setting")) || el).getBoundingClientRect();

/** Where to begin: what's chosen already, the main button, or the first one. */
export function first(root: HTMLElement): HTMLElement | null {
  const page = root.matches(".app") ? root.querySelector<HTMLElement>(".view")! : root;
  const all = choices(page).filter((el) => !rowOf(el) && inSight(el));
  return (
    all.find((el) => el.matches('.current, [aria-current="true"]')) ??
    all.find((el) => el.matches(".btn.primary")) ??
    all.find((el) => el.matches('.on, .selected, [aria-checked="true"]')) ??
    all[0] ??
    choices(root)[0] ??
    null
  );
}

function remember(el: HTMLElement) {
  place = el.getBoundingClientRect();
  if (!document.querySelector(LAYERS.join())) onPage = el;
}

/** Moves the highlight and nothing else: the list stays where it is. */
export function mark(el: HTMLElement | null) {
  at?.removeAttribute(MARK);
  at = el;
  if (!el) return;
  const typing = document.activeElement;
  if (typing instanceof HTMLElement && typing !== el && typing.matches("input, textarea")) typing.blur();
  shown = true;
  el.setAttribute(MARK, "");
  remember(el);
}

/** The same, and brings it into sight. */
export function put(el: HTMLElement | null) {
  mark(el);
  if (!el) return;
  // In a list, the row above or below stays in sight too.
  const list = scroller(el);
  if (list) {
    const r = el.getBoundingClientRect();
    const s = list.getBoundingClientRect();
    const room = Math.min(72, s.height / 4);
    if (r.top < s.top + room) list.scrollBy({ top: r.top - s.top - room });
    else if (r.bottom > s.bottom - room) list.scrollBy({ top: Math.min(r.bottom - s.bottom + room, r.top - s.top - room) });
  }
  remember(el);
}

/** Where it was on this page doesn't matter on the next one. */
export function leavePage() {
  put(null);
  onPage = place = null;
}

/** The mouse takes over: the highlight goes until the next press. */
export function hide() {
  shown = false;
  at?.removeAttribute(MARK);
}

/** Puts the highlight where it belongs if something opened, closed or went away. True if it had
 *  to move. */
export function settle(): boolean {
  const root = layer();
  if (at?.isConnected && root.contains(at) && visible(at)) return false;
  const back = root.matches(".app") && onPage?.isConnected && visible(onPage) ? onPage : null;
  const near = () => {
    if (!place || !root.matches(".app")) return null;
    const [x, y] = [place.left + place.width / 2, place.top + place.height / 2];
    const away = (el: HTMLElement) => {
      const r = el.getBoundingClientRect();
      return Math.hypot(r.left + r.width / 2 - x, r.top + r.height / 2 - y);
    };
    return choices(root).filter((el) => inSight(el) && !rowOf(el)).sort((a, b) => away(a) - away(b))[0];
  };
  put(back ?? near() ?? first(root));
  return true;
}

/** The same a little later, when what was pressed has opened or closed something. */
export const settleSoon = () => [60, 260].forEach((ms) => setTimeout(() => shown && settle(), ms));

/** Whether the page has come in, and isn't still making room for it. */
export const pageIsIn = () => !!document.querySelector(`[data-page="${getState().view}"]`);

/** Puts the highlight on a page as soon as it has come in. */
export function begin(view: ViewId, tries = 20) {
  if (at || getState().view !== view) return;
  const page = document.querySelector<HTMLElement>(`[data-page="${view}"]`);
  if (page && choices(page).length) put(first(layer()));
  else if (tries) setTimeout(() => begin(view, tries - 1), 60);
}
