import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { connect, toast } from "./lib/store";
import "./styles.css";

async function start() {
  // In a plain browser during development, fake the engine for UI work.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    (await import("./lib/devmock")).installMock();
  }
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
  connect().catch((e) => toast(`Could not reach the engine: ${e}`, "error"));
}

start();
