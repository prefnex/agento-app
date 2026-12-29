import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrent, onOpenUrl } from "@tauri-apps/plugin-deep-link";
import { openUrl } from "@tauri-apps/plugin-opener";
import { toast } from "sonner";
import { request } from "@/gateway/api";
import type { Schema } from "@/gateway/contract";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { expireShared } from "@/gateway/shared";

const CALLBACK = "agento://auth/callback";
const PENDING_KEY = "agento.browser-sign-in";
const LIFETIME_MS = 5 * 60_000;
/** The browser opens the app a moment after the window gets the focus back. */
const GRACE_MS = 4000;
const PADDING = /=+$/;

interface PendingSignIn {
  startedAt: number;
  state: string;
  verifier: string;
}

export class BrowserFlowCancelled extends Error {}

export async function openExternal(url: string): Promise<void> {
  if (isTauri()) {
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener");
  }
}

function base64Url(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(PADDING, "");
}

const randomText = () => base64Url(crypto.getRandomValues(new Uint8Array(32)));

async function challengeOf(verifier: string): Promise<string> {
  const bytes = new TextEncoder().encode(verifier);
  return base64Url(
    new Uint8Array(await crypto.subtle.digest("SHA-256", bytes))
  );
}

function takePending(state: string | null): PendingSignIn | null {
  const saved = localStorage.getItem(PENDING_KEY);
  const pending: PendingSignIn | null = saved ? JSON.parse(saved) : null;
  if (!pending || pending.state !== state) {
    return null;
  }
  localStorage.removeItem(PENDING_KEY);
  return Date.now() - pending.startedAt < LIFETIME_MS ? pending : null;
}

/** Waits for the user to come back from the browser. */
function untilFocused(signal?: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    // The click that opened the browser can still hold the focus for a moment.
    const start = setTimeout(() => {
      window.addEventListener("focus", () => resolve(), { once: true, signal });
    }, 1000);
    signal?.addEventListener("abort", () => clearTimeout(start));
  });
}

let settle: ((error?: unknown) => void) | null = null;

/**
 * T109 API-14: signs in on the site, where a passkey works, and gets a token
 * back through `agento://auth/callback`. Also confirms who the user is before
 * a sensitive change, because the new token is a fresh sign-in.
 */
export async function signInWithBrowser(): Promise<void> {
  const pending: PendingSignIn = {
    startedAt: Date.now(),
    state: randomText(),
    verifier: randomText(),
  };
  localStorage.setItem(PENDING_KEY, JSON.stringify(pending));
  const query = new URLSearchParams({
    state: pending.state,
    code_challenge: await challengeOf(pending.verifier),
    code_challenge_method: "S256",
  });
  await openExternal(`${session.instance}/app/authorize?${query}`);

  const waiting = new AbortController();
  const finished = new Promise<void>((resolve, reject) => {
    settle = (error) => (error ? reject(error) : resolve());
  });
  const cancelled = untilFocused(waiting.signal)
    .then(() => new Promise((resolve) => setTimeout(resolve, GRACE_MS)))
    .then(() => {
      throw new BrowserFlowCancelled();
    });
  try {
    await Promise.race([finished, cancelled]);
  } finally {
    waiting.abort();
    settle = null;
  }
}

/** Returns true when the address was the end of a sign-in this app started. */
export async function finishBrowserSignIn(address: string): Promise<boolean> {
  if (!address.startsWith(CALLBACK)) {
    return false;
  }
  const query = new URL(address).searchParams;
  const pending = takePending(query.get("state"));
  const code = query.get("code");
  if (!(pending && code)) {
    return false;
  }
  try {
    const { token } = await request<Schema<"SignedIn">>(
      "POST",
      "/auth/browser/exchange",
      {
        body: { code, codeVerifier: pending.verifier },
      }
    );
    if (session.token) {
      // The new sign-in replaces this device's old one.
      await request("POST", "/auth/logout").catch(() => undefined);
    }
    await session.signIn(token);
    expireShared();
    settle?.();
    return true;
  } catch (error) {
    if (!settle) {
      throw error;
    }
    settle(error);
    return true;
  }
}

/** Tells `onSignedIn` about a sign-in that no page was waiting for. */
export async function listenForBrowser(onSignedIn: () => void): Promise<void> {
  if (!isTauri()) {
    return;
  }
  const handle = async (addresses: string[]) => {
    for (const address of addresses) {
      const isExpected = settle !== null;
      if (await finishBrowserSignIn(address).catch(() => false)) {
        await getCurrentWindow().setFocus();
        if (!isExpected) {
          onSignedIn();
        }
      }
    }
  };
  await onOpenUrl(handle);
}

/** The app was closed and the browser opened it. */
export async function finishSignInFromLaunch(): Promise<void> {
  if (isTauri()) {
    for (const address of (await getCurrent()) ?? []) {
      await finishBrowserSignIn(address).catch(() => false);
    }
  }
}

function sayContinueInBrowser(): void {
  toast.info(translate(session.locale, "app.continueInBrowser"), {
    id: "browser",
  });
}

/** INT-04: connecting a service happens on the provider's page. */
export async function startConnection(
  connector: string,
  query: URLSearchParams
): Promise<void> {
  const { url } = await request<{ url: string }>(
    "POST",
    `/connections/${encodeURIComponent(connector)}/browser-url`,
    {
      body: {
        intent: query.get("intent") ?? "connect",
        connectionId: query.get("connectionId") ?? undefined,
      },
    }
  );
  await openExternal(url);
  sayContinueInBrowser();
}

/** Adding a passkey happens on the site: a passkey belongs to its address. */
export async function addPasskeyInBrowser(): Promise<void> {
  const { url } = await request<{ url: string }>(
    "POST",
    "/settings/security/passkeys/browser-url"
  );
  await openExternal(url);
  sayContinueInBrowser();
}
