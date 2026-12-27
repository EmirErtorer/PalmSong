import { App } from "./App";
import { prepareController } from "./components/Controller3D";
import { api } from "./lib/api";
import "./lib/os";
import { followScrollbars } from "./lib/scrollbars";
import { matchMusic } from "./lib/music";
import { connect, toast } from "./lib/store";
import { start } from "./start";
import { translateMenus } from "./i18n/native";
import { fromRust, tx } from "./i18n";

/** What breaks here is found in the log, and so in bug reports. */
const tell = (what: unknown) => api.windowError(what instanceof Error ? `${what.message}\n${what.stack ?? ""}` : String(what)).catch(() => {});

start(<App />).then(() => {
  translateMenus().catch(tell);
  followScrollbars();
  window.addEventListener("error", (e) => tell(e.error ?? e.message));
  window.addEventListener("unhandledrejection", (e) => tell(e.reason));
  matchMusic().catch(tell);
  connect().catch((e) => toast(tx("Something went wrong. Restart PalmSong. ({error})", { error: fromRust(e) }), "error"));
  // Ready before someone opens it, but after everything else has started.
  setTimeout(prepareController, 1500);
});
