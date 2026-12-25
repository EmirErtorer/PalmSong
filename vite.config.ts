import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { poFiles } from "./tools/l10n/po.mjs";

// Tauri expects a fixed port and no screen clearing.
export default defineConfig({
  plugins: [react(), poFiles()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/target/**"] } },
  build: {
    target: "safari16",
    rollupOptions: { input: { main: "index.html", panel: "panel.html" } },
  },
});
