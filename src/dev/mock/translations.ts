/** The languages the translation window offers. */
export function catalog() {
  const l = (kind: string, code: string, name: string, ownName: string, mb: number, installed = false) => ({
    kind,
    code,
    name,
    ownName,
    size: installed ? 0 : mb * 1e6,
    fullSize: mb * 1e6,
    installed,
  });
  return {
    to: [
      l("to", "en", "English", "English", 118),
      l("to", "es", "Spanish", "Español", 236),
      l("to", "fr", "French", "Français", 229),
      l("to", "de", "German", "Deutsch", 228),
      l("to", "it", "Italian", "Italiano", 254),
      l("to", "pt", "Portuguese", "Português", 235),
      l("to", "tr", "Turkish", "Türkçe", 657, true),
      l("to", "nl", "Dutch", "Nederlands", 238),
      l("to", "ru", "Russian", "Русский", 235),
      l("to", "ja", "Japanese", "日本語", 231),
    ],
    from: [
      l("from", "tr", "Turkish", "Türkçe", 538),
      l("from", "es", "Spanish", "Español", 121, true),
      l("from", "fr", "French", "Français", 114),
      l("from", "de", "German", "Deutsch", 113),
      l("from", "it", "Italian", "Italiano", 139),
      l("from", "ko", "Korean", "한국어", 121),
    ],
    onDisk: 778e6,
  };
}
