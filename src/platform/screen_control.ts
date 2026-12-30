import { invoke, isTauri } from "@tauri-apps/api/core";
import type { Schema } from "@/gateway/contract";

/** The native side of screen control (P026, T306). A browser has none. */
export async function readSupport(): Promise<Schema<"ScreenControlSupport"> | null> {
  return isTauri() ? await invoke("screen_control_support") : null;
}

/** What this computer is, in short. Read when the app starts, and kept on it. */
export async function readDevice(): Promise<Schema<"DeviceSystem"> | null> {
  return isTauri() ? await invoke("read_device") : null;
}

export async function openPermissions(): Promise<void> {
  await invoke("open_screen_control_permissions");
}

/** This device's own switches: without one the app refuses whatever the server sends. */
export async function setEnabledHere(
  isEnabled: boolean,
  kind: Schema<"ScreenControlSession">["kind"] = "screen"
): Promise<void> {
  if (isTauri()) {
    await invoke("set_screen_control_enabled", { isEnabled, kind });
  }
}

export async function perform(
  command: Schema<"DeviceCommand">
): Promise<Schema<"DeviceCommandResult">> {
  return await invoke("perform_device_command", { command });
}
