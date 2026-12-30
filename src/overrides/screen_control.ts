import { request } from "@/gateway/api";
import type { Schema } from "@/gateway/contract";
import { session } from "@/gateway/session";
import {
  openPermissions,
  readDevice,
  readSupport,
  setEnabledHere,
} from "@/platform/screen_control";

/** Replaces the site's `lib/screen_control.ts`: here there is a screen to control. */
export type ScreenControlSupport = Schema<"ScreenControlSupport">;

export const readScreenControlSupport = readSupport;
export const openScreenControlPermissions = openPermissions;

export async function saveScreenControl(
  enabled: boolean,
  support: ScreenControlSupport
): Promise<void> {
  // Off here first, so it is off even when the server can't be told.
  if (!enabled) {
    await setEnabledHere(false);
  }
  await request("PUT", "/settings/security/screen-control", {
    body: { enabled, support },
  });
  if (enabled) {
    await setEnabledHere(true);
  }
}

/** What the server was last told, and by whom. */
let told = "";

/**
 * Tells the server what the system allows now, so the assistant never
 * promises more, and what this computer is (P026 SCN-06). Sent once per sign-in and after each change. A server from
 * before screen control has no place for it.
 */
export async function reportScreenControlSupport(): Promise<void> {
  const { token } = session;
  if (!token) {
    return;
  }
  // Without its details it is still a device that can be controlled.
  const [support, system] = await Promise.all([
    readSupport(),
    readDevice().catch(() => null),
  ]);
  const report = `${token} ${support} ${JSON.stringify(system)}`;
  if (!support || told === report) {
    return;
  }
  try {
    await request("PUT", "/settings/security/screen-control", {
      body: { support, ...(system ? { system } : {}) },
    });
    told = report;
  } catch {
    // The next connection tells it again.
  }
}
