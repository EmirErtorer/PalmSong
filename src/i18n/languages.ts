// The languages the app speaks. To add one: a line here, then `pnpm texts` makes its file in po/.

export type LangCode = "en" | "tr" | "de" | "fr" | "es" | "pt_BR" | "it" | "pl" | "ru" | "ja" | "ko" | "zh_CN" | "ar" | "fa";

/** Each in its own words, so people find theirs whatever the app is set to. */
export const LANGUAGES: { code: LangCode; name: string }[] = [
  { code: "en", name: "English" },
  { code: "de", name: "Deutsch" },
  { code: "es", name: "Español" },
  { code: "fr", name: "Français" },
  { code: "it", name: "Italiano" },
  { code: "pl", name: "Polski" },
  { code: "pt_BR", name: "Português (Brasil)" },
  { code: "tr", name: "Türkçe" },
  { code: "ru", name: "Русский" },
  { code: "ja", name: "日本語" },
  { code: "ko", name: "한국어" },
  { code: "zh_CN", name: "简体中文" },
  { code: "ar", name: "العربية" },
  { code: "fa", name: "فارسی" },
];

/** Written from right to left. */
export const RTL: LangCode[] = ["ar", "fa"];

/** The first of the system's languages the app speaks, or English. */
export function matchLanguage(wanted: readonly string[]): LangCode {
  for (const tag of wanted) {
    const [lang, ...rest] = tag.replace(/_/g, "-").split("-");
    // Traditional Chinese isn't here, and readers of it are better off with their next language.
    if (lang.toLowerCase() === "zh") {
      if (rest.some((r) => /^(hant|tw|hk|mo)$/i.test(r))) continue;
      return "zh_CN";
    }
    const found = LANGUAGES.find((l) => l.code.split("_")[0] === lang.toLowerCase());
    if (found) return found.code;
  }
  return "en";
}
