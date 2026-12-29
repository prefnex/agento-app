import { isTauri } from "@tauri-apps/api/core";
import { platform } from "@tauri-apps/plugin-os";
import { version } from "../../package.json";

/** Names this device in the account's list of devices. */
export function clientHeader(): string {
  const os = isTauri() ? platform() : "linux";
  return `app/${version}; os=${os}`;
}
