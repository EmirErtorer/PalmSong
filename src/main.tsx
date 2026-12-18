import { App } from "./App";
import { api } from "./lib/api";
import "./lib/os";
import { connect, toast } from "./lib/store";
import { start } from "./start";

/** What breaks here is found in the log, and so in bug reports. */
const tell = (what: unknown) => api.windowError(what instanceof Error ? `${what.message}\n${what.stack ?? ""}` : String(what)).catch(() => {});

start(<App />).then(() => {
  window.addEventListener("error", (e) => tell(e.error ?? e.message));
  window.addEventListener("unhandledrejection", (e) => tell(e.reason));
  connect().catch((e) => toast(`Could not reach the engine: ${e}`, "error"));
});
