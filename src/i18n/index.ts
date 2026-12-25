// The app's texts in other languages. The English text is the key: tx("Add songs to {list}", { list }).
// The translations are in po/, one file per language, and an untranslated text shows in English.
// A language is loaded before the rest of the page (see open-main.ts), so tx works anywhere, also in
// constants. Changing it loads the page again; the music plays on in the engine.
import { CONTEXT, formsOf } from "../../tools/l10n/po.mjs";
import { LANGUAGES, matchLanguage, RTL, type LangCode } from "./languages";
import { RUST_TEXTS } from "./rust";

type Vars = Record<string, string | number | null | undefined>;
type Catalogue = Record<string, string | string[]>;

const FILES = import.meta.glob<{ default: Catalogue }>("./po/*.po");
const KEY = "palmsong.language";
const RETURN = "palmsong.language.return";

/** The language in use. */
export let lang: LangCode = "en";
let texts: Catalogue = {};
/** The language as the web writes it: "pt-BR". */
let tag = "en";
/** The page runs from right to left. */
export let rtl = false;
let plurals = new Intl.PluralRules("en");
let numbers = new Intl.NumberFormat("en");
let percents = new Intl.NumberFormat("en", { style: "percent" });

/** The language picked in Settings, or null to follow the system. */
export function pickedLanguage(): LangCode | null {
  const k = localStorage.getItem(KEY);
  return LANGUAGES.find((l) => l.code === k)?.code ?? null;
}

export const systemLanguage = () => matchLanguage(navigator.languages);

export async function loadLanguage() {
  lang = pickedLanguage() ?? systemLanguage();
  tag = lang.replace("_", "-");
  rtl = RTL.includes(lang);
  // Times and measures are in these digits, so the other numbers are too.
  if (rtl) tag += "-u-nu-latn";
  plurals = new Intl.PluralRules(tag);
  numbers = new Intl.NumberFormat(tag);
  percents = new Intl.NumberFormat(tag, { style: "percent" });
  document.documentElement.lang = lang.replace("_", "-");
  document.documentElement.dir = rtl ? "rtl" : "ltr";
  try {
    if (lang !== "en") texts = (await FILES[`./po/${lang}.po`]()).default;
  } catch (e) {
    console.error("this language couldn't be loaded", e);
  }
  // Picked in the app's other window.
  window.addEventListener("storage", (e) => e.key === KEY && location.reload());
}

/** Shows the app in another language, back at the same place. */
export function pickLanguage(code: LangCode | null, back: object) {
  const before = lang;
  if (code) localStorage.setItem(KEY, code);
  else localStorage.removeItem(KEY);
  if ((code ?? systemLanguage()) === before) return;
  sessionStorage.setItem(RETURN, JSON.stringify(back));
  location.reload();
}

/** Where the app was when the language changed. */
export function cameBackTo<T extends object>(): Partial<T> {
  const s = sessionStorage.getItem(RETURN);
  sessionStorage.removeItem(RETURN);
  return s ? (JSON.parse(s) as Partial<T>) : {};
}

const fill = (s: string, vars?: Vars) => (vars ? s.replace(/\{(\w+)\}/g, (all, k: string) => (k in vars ? apart(String(vars[k] ?? "")) : all)) : s);
/** A name in Latin letters or a number with its sign keeps its own direction, with its dots and brackets, among words that run
 *  from right to left. The marks around it can't be seen. */
const apart = (s: string) => (rtl && /[A-Za-z]|^[+-]/.test(s) ? `\u2068${s}\u2069` : s);
/** A text without those marks, for a name or a file. */
export const unmarked = (s: string) => s.replace(/[\u2068\u2069]/g, "");

const find = (key: string) => {
  const s = texts[key];
  return typeof s === "string" ? s : undefined;
};

/** A text in the app's language. */
export const tx = (text: string, vars?: Vars) => fill(find(text) ?? text, vars);

/** A text whose English has more than one meaning; `about` tells the translator which one. */
export const txc = (about: string, text: string, vars?: Vars) => fill(find(about + CONTEXT + text) ?? text, vars);

/** A text with a number in it, {n}: txn(3, "{n} song", "{n} songs"). */
export function txn(n: number, one: string, other: string, vars?: Vars) {
  const all = { n: num(n), ...vars };
  const s = texts[one];
  if (!Array.isArray(s)) return fill(n === 1 ? one : other, all);
  const k = formsOf(lang).indexOf(plurals.select(n));
  return fill(s[k < 0 ? s.length - 1 : k], all);
}

/** A number as this language writes it: 12,480 or 12.480. */
export const num = (n: number, decimals?: number) =>
  decimals == null ? numbers.format(n) : n.toLocaleString(tag, { minimumFractionDigits: decimals, maximumFractionDigits: decimals });
/** From one number to another, the first one on the left in every language: 2010–2019. */
export const range = (from: string | number, to: string | number) => (rtl ? `\u2068${from}–${to}\u2069` : `${from}–${to}`);
/** 0.4 as "40%", "%40" or "40 %". */
export const percent = (part: number, decimals?: number) =>
  decimals == null ? percents.format(Math.round(part * 100) / 100) : part.toLocaleString(tag, { style: "percent", minimumFractionDigits: decimals, maximumFractionDigits: decimals });
/** A name in the middle of an English sentence. Other languages keep it as it's written. */
export const lower = (s: string) => (lang === "en" ? s.toLowerCase() : s);
export const upper = (s: string) => s.toLocaleUpperCase(capsLang(s) ?? tag);
/** What `lang` a label in capitals needs: in Turkish, kick would become KİCK. */
export const capsLang = (s: string) => (lang === "tr" && /kick|hi-hat/i.test(s) ? "en" : undefined);
/** Between two parts of a sentence. */
export const comma = () => (lang === "ja" ? "、" : lang === "zh_CN" ? "，" : rtl ? "، " : ", ");
/** For Intl's own formats. */
export const langTag = () => tag;

let rust: { is: RegExp; names: string[]; text: string }[] | null = null;
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** A message from the engine in the app's language. What isn't known, such as an error from the
 *  system, stays as it is. */
export function fromRust(e: unknown): string {
  const said = e instanceof Error ? e.message : String(e ?? "");
  if (lang === "en" || !said) return said;
  if (find(said)) return tx(said);
  rust ??= RUST_TEXTS.filter((t) => t.includes("{")).map((text) => ({
    text,
    names: [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]),
    is: new RegExp(`^${escape(text).replace(/\\\{\w+\\\}/g, "([\\s\\S]*?)")}$`),
  }));
  for (const r of rust) {
    const m = said.match(r.is);
    if (m) return tx(r.text, Object.fromEntries(r.names.map((n, i) => [n, fromRust(m[i + 1])])));
  }
  return said;
}
