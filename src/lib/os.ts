// Which system the app runs on, and the words that change with it. The page gets data-os="mac",
// "windows" or "linux" for the few styles that differ.
import { tx } from "../i18n";

type Os = "mac" | "windows" | "linux";

const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;

export const os: Os = /Mac/.test(ua) ? "mac" : /Windows/.test(ua) ? "windows" : "linux";
export const isMac = os === "mac";
export const isWindows = os === "windows";

/** A shortcut as it's written on this system: "⌘K" or "Ctrl K". */
export const shortcut = (k: string) => `${isMac ? "⌘" : "Ctrl "}${k}`;
/** The key shortcuts are held with. */
export const modKey = isMac ? "⌘" : tx("Ctrl");

/** The choice to feel everything that plays. */
export const anySound = isMac ? tx("Any sound on this Mac") : tx("Any sound on this computer");
/** The setting for PalmSong's small icon beside the clock. */
export const trayPulses = isMac
  ? tx("Menu-bar icon pulses with the beat")
  : os === "windows"
    ? tx("Taskbar icon pulses with the beat")
    : tx("Top-bar icon pulses with the beat");
/** Where Bluetooth devices are paired. */
export const bluetoothSettings = isMac
  ? tx("System Settings > Bluetooth")
  : os === "windows"
    ? tx("Settings > Bluetooth & devices")
    : tx("the Bluetooth settings");

/** A title as a file's name, on every system. */
export const safeName = (title: string) => title.replace(/[/\\:*?"<>|]/g, "-");

if (typeof document !== "undefined") document.documentElement.dataset.os = os;
