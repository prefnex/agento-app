import {
  addPasskeyInBrowser,
  BrowserFlowCancelled,
  signInWithBrowser,
} from "@/platform/browser_flows";

/**
 * Replaces the site's `lib/passkey.ts`. A passkey belongs to the address of
 * the site, so each of these opens the browser instead (T109 API-14).
 */
export type PasskeyErrorKey = "cancelled" | "unsupported" | "invalid";

export async function signInWithPasskey(): Promise<string | null> {
  await signInWithBrowser();
  return null;
}

export async function registerPasskey(_name: string): Promise<void> {
  await addPasskeyInBrowser();
}

export async function reauthWithPasskey(): Promise<void> {
  await signInWithBrowser();
}

export function isPasskeySupported(): boolean {
  return true;
}

export function passkeyErrorKey(error: unknown): PasskeyErrorKey {
  return error instanceof BrowserFlowCancelled ? "cancelled" : "invalid";
}
