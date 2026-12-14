// How the controller is connected, and the button that gets full haptics over
// Bluetooth: they need Game Mode, which macOS turns on for a full-screen app.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { toast, useStore } from "../lib/store";
import type { DeviceStatus } from "../lib/types";
import { IconExpand } from "./Icons";
import { isMac } from "../lib/os";

export const onBluetooth = (d: DeviceStatus | null | undefined) => !!d?.connected && d.link === "Bluetooth";

/** On Bluetooth, wanting full haptics and not getting them. */
export const needsFullScreen = (d: DeviceStatus | null | undefined) => onBluetooth(d) && d!.path === "audio" && !d!.haptic_stream;

export const linkName = (d: DeviceStatus) => (d.link === "Bluetooth" ? "Bluetooth" : "USB");

export const linkDot = (d: DeviceStatus | null | undefined) => `dot ${d?.haptic_stream ? "on" : d?.connected ? "warn" : ""}`;

/** What the hands get right now, in two words. */
export function linkText(d: DeviceStatus | null | undefined): string {
  if (!d?.connected) return "No controller";
  if (d.haptic_stream) return "Haptics live";
  if (d.path === "off") return "Haptics off";
  if (d.path === "rumble") return "Rumble mode";
  return onBluetooth(d) ? "Simple rumble" : "Connecting audio…";
}

function useFullScreen(): boolean {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const w = getCurrentWindow();
    const check = () => w.isFullscreen().then((v) => setOn(!!v)).catch(() => {});
    check();
    const un = w.onResized(check);
    return () => {
      un.then((f) => f());
    };
  }, []);
  return on;
}

/** Shown while on Bluetooth: the way into full haptics, or back out. */
export function BluetoothHint() {
  const device = useStore((s) => s.device);
  const full = useFullScreen();
  const needs = needsFullScreen(device);
  // Game Mode takes a moment to come on.
  const [waited, setWaited] = useState(false);
  useEffect(() => {
    setWaited(false);
    if (!full || !needs) return;
    const t = setTimeout(() => setWaited(true), 6000);
    return () => clearTimeout(t);
  }, [full, needs]);
  if (!onBluetooth(device) || (!needs && !full)) return null;
  const go = (on: boolean) => api.fullScreen(on).catch((e) => toast(`Couldn't change full screen: ${e}`, "error"));
  return (
    <div className="bt-hint">
      {needs && (
        <span>
          {!full
            ? "You're on Bluetooth: simple rumble in a window, full haptics in full screen."
            : waited
              ? isMac
                ? "Game Mode isn't on, so Bluetooth stays slow. Click the game controller icon in the menu bar, or plug in the cable."
                : "Bluetooth stays slow here. Plug in the cable for full haptics."
              : isMac
                ? "Waiting for Game Mode…"
                : "Waiting for the link to speed up…"}
        </span>
      )}
      <button className={`btn small ${needs && !full ? "primary" : ""}`} onClick={() => go(!full)}>
        <IconExpand /> {full ? "Leave full screen" : "Full screen"}
      </button>
    </div>
  );
}
