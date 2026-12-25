// Which system the app runs on, and the words that change with it. The page gets data-os="mac",
// "windows" or "linux" for the few styles that differ.

type Os = "mac" | "windows" | "linux";

const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;

export const os: Os = /Mac/.test(ua) ? "mac" : /Windows/.test(ua) ? "windows" : "linux";
export const isMac = os === "mac";
export const isWindows = os === "windows";

/** A shortcut as it's written on this system: "⌘K" or "Ctrl K". */
export const shortcut = (k: string) => `${isMac ? "⌘" : "Ctrl "}${k}`;
/** The key shortcuts are held with. */
export const modKey = isMac ? "⌘" : "Ctrl";

/** "this Mac" or "this computer". */
export const thisComputer = isMac ? "this Mac" : "this computer";
/** "your Mac" or "your computer". */
export const yourComputer = isMac ? "your Mac" : "your computer";
/** PalmSong's small icon beside the clock. */
export const trayIcon = isMac ? "Menu-bar icon" : os === "windows" ? "Taskbar icon" : "Top-bar icon";
/** Where Bluetooth devices are paired. */
export const bluetoothSettings = isMac
  ? "System Settings, under Bluetooth"
  : os === "windows"
    ? "Settings, under Bluetooth & devices"
    : "your Bluetooth settings";

/** A title as a file's name, on every system. */
export const safeName = (title: string) => title.replace(/[/\\:*?"<>|]/g, "-");

if (typeof document !== "undefined") document.documentElement.dataset.os = os;
