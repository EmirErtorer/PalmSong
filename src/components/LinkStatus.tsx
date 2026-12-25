// How the controller is connected, and the button that gets full haptics over
// Bluetooth: they need Game Mode, which macOS turns on for a full-screen app.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { toast, useStore } from "../lib/store";
import type { DeviceStatus } from "../lib/types";
import { IconExpand } from "./Icons";
import { fromRust, tx } from "../i18n";
import { isMac } from "../lib/os";

export const onBluetooth = (d: DeviceStatus | null | undefined) => !!d?.connected && d.link === "Bluetooth";

/** On Bluetooth, wanting full haptics and not getting them. */
export const needsFullScreen = (d: DeviceStatus | null | undefined) => onBluetooth(d) && d!.path === "audio" && !d!.haptic_stream;

export const linkName = (d: DeviceStatus) => (d.link === "Bluetooth" ? "Bluetooth" : "USB");

export const linkDot = (d: DeviceStatus | null | undefined) => `dot ${d?.haptic_stream ? "on" : d?.connected ? "warn" : ""}`;

/** What the hands get right now, in two words. */
export function linkText(d: DeviceStatus | null | undefined): string {
  if (d?.blocked && !d.connected) return tx("Not allowed yet");
  if (!d?.connected) return tx("No controller");
  if (d.haptic_stream) return tx("Haptics live");
  if (d.path === "off") return tx("Haptics off");
  if (d.path === "rumble") return tx("Rumble mode");
  return onBluetooth(d) ? tx("Simple rumble") : tx("Connecting audio…");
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

/** The controller is there but Linux keeps it from apps: the button that changes it. */
function BlockedHint() {
  const [asking, setAsking] = useState(false);
  const allow = async () => {
    setAsking(true);
    try {
      await api.controllerAllow();
    } catch (e) {
      toast(fromRust(e), "error");
    }
    setAsking(false);
  };
  return (
    <div className="bt-hint">
      <span>{tx("Your controller is connected, but this system doesn't let apps use it yet. It asks for your password once.")}</span>
      <button className="btn small primary" onClick={allow} disabled={asking}>{tx("Allow")}</button>
    </div>
  );
}

/** What's in the way of full haptics, with the button that helps. */
export function LinkHint() {
  const device = useStore((s) => s.device);
  return device?.blocked && !device.connected ? <BlockedHint /> : <BluetoothHint />;
}

/** Shown while on Bluetooth: the way into full haptics, or back out. */
function BluetoothHint() {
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
  const go = (on: boolean) => api.fullScreen(on).catch((e) => toast(tx("Couldn't change full screen: {error}", { error: fromRust(e) }), "error"));
  return (
    <div className="bt-hint">
      {needs && (
        <span>
          {!full
            ? tx("You're on Bluetooth: simple rumble in a window, full haptics in full screen.")
            : waited
              ? isMac
                ? tx("Game Mode isn't on, so Bluetooth stays slow. Click the game controller icon in the menu bar, or plug in the cable.")
                : tx("Bluetooth stays slow here. Plug in the cable for full haptics.")
              : isMac
                ? tx("Waiting for Game Mode…")
                : tx("Waiting for the link to speed up…")}
        </span>
      )}
      <button className={`btn small ${needs && !full ? "primary" : ""}`} onClick={() => go(!full)}>
        <IconExpand /> {full ? tx("Leave full screen") : tx("Full screen")}
      </button>
    </div>
  );
}
