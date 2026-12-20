// Puts a window's page on the screen (the main window and the panel).
import { MotionConfig } from "motion/react";
import { StrictMode, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { followTheme } from "./lib/theme";
import { followCorners } from "./lib/corners";
import "./styles/index.css";

export async function start(page: ReactNode) {
  followTheme();
  followCorners();
  // In a plain browser during development, fake the engine for UI work.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    (await import("./dev/mock")).installMock();
  }
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <MotionConfig reducedMotion="user">{page}</MotionConfig>
    </StrictMode>,
  );
}
