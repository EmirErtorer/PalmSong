import { App } from "./App";
import { prepareController } from "./components/Controller3D";
import { api } from "./lib/api";
import "./lib/os";
import { followScrollbars } from "./lib/scrollbars";
import { connect, toast } from "./lib/store";
import { start } from "./start";

/** What breaks here is found in the log, and so in bug reports. */
const tell = (what: unknown) => api.windowError(what instanceof Error ? `${what.message}\n${what.stack ?? ""}` : String(what)).catch(() => {});

start(<App />).then(() => {
  followScrollbars();
  window.addEventListener("error", (e) => tell(e.error ?? e.message));
  window.addEventListener("unhandledrejection", (e) => tell(e.reason));
  connect().catch((e) => toast(`Something went wrong. Restart PalmSong. (${e})`, "error"));
  // Ready before someone opens it, but after everything else has started.
  setTimeout(prepareController, 1500);
});
