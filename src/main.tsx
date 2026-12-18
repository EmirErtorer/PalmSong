import { MotionConfig } from "motion/react";
import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { api } from "./lib/api";
import { connect, toast } from "./lib/store";
import "./lib/os";
import { followTheme } from "./lib/theme";
import "./styles/index.css";

async function start() {
  followTheme();
  // In a plain browser during development, fake the engine for UI work.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    (await import("./lib/devmock")).installMock();
  }
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <MotionConfig reducedMotion="user">
        <App />
      </MotionConfig>
    </React.StrictMode>,
  );
  // What breaks here is found in the log, and so in bug reports.
  const tell = (what: unknown) => api.windowError(what instanceof Error ? `${what.message}\n${what.stack ?? ""}` : String(what)).catch(() => {});
  window.addEventListener("error", (e) => tell(e.error ?? e.message));
  window.addEventListener("unhandledrejection", (e) => tell(e.reason));
  connect().catch((e) => toast(`Could not reach the engine: ${e}`, "error"));
}

start();
