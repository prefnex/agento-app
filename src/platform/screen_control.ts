import { invoke, isTauri } from "@tauri-apps/api/core";
import type { Schema } from "@/gateway/contract";

/**
 * The sign that is always on screen during a session (SCN-30) comes with K117.
 * The app refuses every command without it, so until then it offers nothing.
 */
const HAS_SESSION_SIGN: boolean = false;

/** The native side of screen control (P026, T306). A browser has none. */
export async function readSupport(): Promise<Schema<"ScreenControlSupport"> | null> {
  return HAS_SESSION_SIGN && isTauri()
    ? await invoke("screen_control_support")
    : null;
}

export async function openPermissions(): Promise<void> {
  await invoke("open_screen_control_permissions");
}

/** This device's own switch: without it the app refuses whatever the server sends. */
export async function setEnabledHere(isEnabled: boolean): Promise<void> {
  if (isTauri()) {
    await invoke("set_screen_control_enabled", { isEnabled });
  }
}

export async function perform(
  command: Schema<"DeviceCommand">
): Promise<Schema<"DeviceCommandResult">> {
  return await invoke("perform_device_command", { command });
}
