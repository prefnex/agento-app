import type { HttpRequestConfig } from "@inertiajs/core";
import { beforeEach, expect, test, vi } from "vitest";
import { findAction } from "@/gateway/actions";
import type { Method } from "@/gateway/api";
import { gateway, type InertiaPage, prepare } from "@/gateway/client";
import { forgetAll } from "@/gateway/memory";
import { loadMessages } from "@/gateway/messages";
import { findPage } from "@/gateway/pages";
import { session } from "@/gateway/session";
import { forgetShared } from "@/gateway/shared";

// Without its types, which are the server's own.
const { "../src/site/registry.ts": registry } = import.meta.glob<{
  routes: Record<string, { methods: string[]; pattern: string }>;
}>("../src/site/registry.ts", { eager: true });

/** Pages and changes that stay on the site, each with its own way in the app. */
const ONLY_ON_THE_SITE = new Set([
  // Links in emails, and pages the browser opens for the app.
  "GET /verify-email/confirm/:token",
  "GET /confirm-email-change/:token",
  "GET /reset-password/:token",
  "POST /reset-password",
  "GET /connections/:connector/callback",
  "GET /app/authorize",
  "POST /app/authorize",
  // Passkeys go through the browser (overrides/passkey.ts).
  "POST /login/passkey/options",
  "POST /login/passkey/verify",
  "POST /settings/security/passkeys/options",
  "POST /settings/security/passkeys",
  "POST /settings/reauth/passkey/options",
  "POST /settings/reauth/passkey/verify",
  // Files (platform/downloads.ts and platform/previews.ts).
  "GET /vault/files/:id/download",
  "GET /vault/files/:id/preview",
  "GET /vault/download-all/:token",
  "GET /settings/security/vault-key/export",
  "GET /settings/privacy/export/download",
  // Its answer is a ticket, not a page (overrides/voice_ticket.ts).
  "POST /chats/:id/voice",
  // No screen of the site calls these.
  "POST /privacy/forget/everything",
  "GET /approvals/:id",
  "POST /approvals/:id/withdraw",
  // For whoever runs the server.
  "GET /settings/system",
]);
const NOT_SCREENS = /^\/(admin|api|__transmit|health|webhooks|telegram)/;

const USER = { id: "user-1", fullName: "Mona", locale: "en" };
const answers = new Map<string, { body?: unknown; status: number }>();
const calls: string[] = [];

function answer(call: string, status: number, body?: unknown): void {
  answers.set(call, { status, body });
}

async function visit(
  method: Method,
  path: string,
  config: Partial<HttpRequestConfig> = {}
): Promise<InertiaPage> {
  const { data } = await gateway.request({
    method: method.toLowerCase(),
    url: new URL(path, window.location.href).href,
    ...config,
  } as HttpRequestConfig);
  return JSON.parse(data);
}

beforeEach(async () => {
  answers.clear();
  calls.length = 0;
  forgetShared();
  forgetAll();
  session.setLocale("en");
  await session.signIn("secret");
  await loadMessages("en");
  window.history.replaceState(null, "", "/spaces");

  answer("GET /me", 200, {
    data: { user: USER, theme: { mode: "system" }, ideasCount: 0 },
  });
  answer("GET /instance", 200, { data: { apiVersion: "v1" } });
  answer("GET /settings", 200, { data: {} });
  answer("GET /spaces", 200, { data: [{ id: "space-1", name: "Home" }] });
  vi.stubGlobal("fetch", (url: string, { method = "GET" } = {}) => {
    const call = `${method} ${new URL(url).pathname.replace("/api/v1", "")}`;
    calls.push(call);
    const { status, body } = answers.get(call) ?? { status: 404 };
    return Promise.resolve(
      new Response(body ? JSON.stringify(body) : null, { status })
    );
  });
});

test("every page and change of the site has its place in the app", () => {
  const missing = Object.values(registry.routes).flatMap(
    ({ methods, pattern }) => {
      const path = pattern
        .replace(":section", "privacy")
        .replaceAll(/:\w+\??/g, "x1");
      return methods
        .filter((method) => method !== "HEAD")
        .filter((method) =>
          method === "GET"
            ? !findPage(path)
            : !findAction(method as Method, path)
        )
        .map((method) => `${method} ${pattern}`)
        .filter(
          (route) => !(ONLY_ON_THE_SITE.has(route) || NOT_SCREENS.test(pattern))
        );
    }
  );
  expect(missing).toEqual([]);
});

test("a change is saved, then the page is read again", async () => {
  answer("POST /spaces", 201, { data: { id: "space-2" } });
  const page = await visit("POST", "/spaces", { data: { name: "Work" } });

  expect(page.component).toBe("spaces/index");
  expect(page.flash.success).toBeTruthy();
  expect(calls.indexOf("POST /spaces")).toBeLessThan(
    calls.indexOf("GET /spaces")
  );
});

test("the assistant's files open, and MEMORY saves only what changed", async () => {
  answer("GET /settings/assistant/documents", 200, {
    data: { documents: [], canEdit: true, maxLength: 8000 },
  });
  answer("GET /memories", 200, {
    data: {
      memories: [{ id: "a" }],
      derived: [{ memoryId: "a", memories: [{ id: "b" }] }],
    },
  });
  answer("POST /memories/changes", 204);
  window.history.replaceState(null, "", "/assistant/files/memory");
  const page = await visit("PUT", "/assistant/files/memory", {
    data: { added: [], changed: [], removed: ["a"] },
  });

  expect(page.component).toBe("assistant/files");
  expect(page.props).toMatchObject({
    file: "memory",
    memories: [{ id: "a" }],
    derivedByMemoryId: { a: [{ id: "b" }] },
    versions: [],
  });
  expect(calls).toContain("POST /memories/changes");
});

test("the welcome and its draft are answered where the API expects them", async () => {
  answer("POST /settings/assistant/welcome", 204);
  answer("POST /settings/assistant/welcome/drafts/d1", 204);
  await visit("POST", "/assistant/welcome", { data: { choice: "writing" } });
  await visit("POST", "/assistant/welcome/drafts/d1", {
    data: { soul: "a", style: "b" },
  });

  expect(calls).toContain("POST /settings/assistant/welcome");
  expect(calls).toContain("POST /settings/assistant/welcome/drafts/d1");
});

test("a voice conversation opens with the token, on the server's own address", async () => {
  const { openVoiceTicket } = await import("@/overrides/voice_ticket");
  answer("POST /conversations/c1/voice", 200, { data: { ticket: "once" } });
  expect(await openVoiceTicket("c1")).toEqual({
    address: "wss://agento.example.com/voice/live",
    ticket: "once",
  });

  answer("POST /conversations/c1/voice", 403, {
    errors: [{ code: "VOICE_REFUSED", message: "Already open" }],
  });
  await expect(openVoiceTicket("c1")).rejects.toMatchObject({
    userMessage: "Already open",
  });
});

test("the voice button is there only with a microphone to give", async () => {
  answer("GET /conversations/c1/messages", 200, {
    data: { conversation: { id: "c1" }, messages: [], voiceAvailable: true },
  });
  answer("GET /conversations", 200, { data: [] });
  answer("GET /conversations/sidebar", 200, { data: {} });
  const isOffered = async () =>
    (await visit("GET", "/chats/c1")).props.voiceAvailable;

  vi.stubGlobal("navigator", { mediaDevices: {} });
  expect(await isOffered()).toBe(true);
  // So it waits for the page itself, not its outline.
  forgetShared();
  forgetAll();
  vi.stubGlobal("navigator", {});
  expect(await isOffered()).toBe(false);
});

test("a refused field shows beside its input", async () => {
  answer("POST /spaces", 422, {
    errors: [{ code: "VALIDATION", field: "name", message: "Name it" }],
  });
  const page = await visit("POST", "/spaces", { data: {} });

  expect(page.component).toBe("spaces/index");
  expect(page.props.errors).toEqual({ name: "Name it" });
});

test("a sign-in that ended opens sign-in, and comes back after it", async () => {
  answer("GET /spaces", 401, { errors: [{ code: "E_UNAUTHORIZED_ACCESS" }] });
  const page = await visit("GET", "/spaces");

  expect(page.component).toBe("auth/login");
  expect(session.token).toBeNull();
  expect(session.takeReturnTo()).toBe("/spaces");
});

test("a page read before opens at once, and is asked for again after", async () => {
  await visit("GET", "/spaces");
  await prepare("/spaces");
  window.history.replaceState(null, "", "/tasks");
  calls.length = 0;

  const page = await visit("GET", "/spaces");
  expect(page.component).toBe("spaces/index");
  expect(page.props.spaces).toEqual([{ id: "space-1", name: "Home" }]);
  expect(calls).toEqual([]);

  window.history.replaceState(null, "", "/spaces");
  await visit("GET", "/spaces");
  expect(calls).toContain("GET /spaces");
});

test("a page never read opens as an outline", async () => {
  await visit("GET", "/spaces");
  calls.length = 0;

  const page = await visit("GET", "/vault");
  expect(page.component).toBe("app/opening");
  expect(page.url).toBe("/vault");
  expect(calls).toEqual([]);
});

test("nothing of one person opens for the next", async () => {
  await visit("GET", "/spaces");
  await prepare("/spaces");
  await visit("POST", "/logout");
  await session.signIn("another");
  window.history.replaceState(null, "", "/tasks");
  calls.length = 0;

  await visit("GET", "/spaces");
  expect(calls).toContain("GET /me");
  expect(calls).toContain("GET /spaces");
});
