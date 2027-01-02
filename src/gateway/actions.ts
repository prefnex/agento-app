import { type Method, request, type UploadProgress } from "./api";
import type { Schema } from "./contract";
import { forgetAll } from "./memory";
import { oneTime } from "./one_time";
import type { Page } from "./pages";
import { createMatcher, fillPath, type Params } from "./routes";
import { type Locale, session } from "./session";
import { forgetShared } from "./shared";

type Values = Record<string, string | number>;

export interface Outcome {
  /** A page to show as it is, without visiting an address. */
  page?: Page;
  /** The text to show, by its key in the language files. */
  success?: string;
  successValues?: Values;
  /** Where to land. The page the user was on when it is missing. */
  to?: string;
}

interface ActionContext {
  data: Record<string, unknown>;
  form: FormData | null;
  /** The path the user acted from. */
  from: string;
  onUploadProgress?: (progress: UploadProgress) => void;
  params: Params;
}

interface Action {
  method: Method;
  pattern: string;
  run: (context: ActionContext) => Promise<Outcome | undefined>;
}

/** `POST /tasks/:id/pause` on the site is `POST /tasks/{id}/pause` in the API. */
function same(
  site: `${Method} ${string}`,
  api: `${Method} ${string}`,
  success?: string
): Action {
  const [method, pattern] = site.split(" ") as [Method, string];
  const [apiMethod, template] = api.split(" ") as [Method, string];
  return {
    method,
    pattern,
    run: async ({ data, params }) => {
      await request(apiMethod, fillPath(template, params), { body: data });
      return { success };
    },
  };
}

function action(site: `${Method} ${string}`, run: Action["run"]): Action {
  const [method, pattern] = site.split(" ") as [Method, string];
  return { method, pattern, run };
}

const timezone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;

type SignInAnswer =
  | Schema<"SignedIn">
  | Schema<"TwoFactorRequired">
  | Schema<"VerificationRequired">;

async function afterSignIn(answer: SignInAnswer): Promise<Outcome> {
  if (answer.status === "signed_in") {
    await session.signIn(answer.token);
    return { to: session.takeReturnTo() };
  }
  if (answer.status === "two_factor_required") {
    session.challenge = answer.challenge;
    return { to: "/login/2fa" };
  }
  return { to: "/verify-email" };
}

/** Repeating a send that got no answer must not store the message twice. */
const unanswered = new Map<string, string>();

async function sendOnce(
  key: string,
  send: (clientMessageId: string) => Promise<unknown>
): Promise<void> {
  const id = unanswered.get(key) ?? crypto.randomUUID();
  unanswered.set(key, id);
  await send(id);
  unanswered.delete(key);
}

async function previewErasure(
  body: object,
  fallback?: string
): Promise<Outcome> {
  const { id, preview } = await request<Schema<"Erasure">>(
    "POST",
    "/erasures",
    { body }
  );
  if (id) {
    return { to: `/privacy/forget/${id}` };
  }
  if (fallback) {
    return { to: fallback };
  }
  return {
    page: {
      component: "privacy/forget_preview",
      messages: ["privacy"],
      props: { deletionRequestId: () => null, preview: () => preview },
    },
  };
}

const SIGN_IN: Action[] = [
  action("POST /login", async ({ data }) =>
    afterSignIn(await request("POST", "/auth/login", { body: data }))
  ),
  action("POST /login/2fa", async ({ data }) =>
    afterSignIn(
      await request("POST", "/auth/login/2fa", {
        body: { ...data, challenge: session.challenge },
      })
    )
  ),
  action("POST /signup", async ({ data }) =>
    afterSignIn(
      await request("POST", "/auth/signup", {
        body: { ...data, locale: session.locale, timezone: timezone() },
      })
    )
  ),
  action("POST /logout", async () => {
    // Signed out here even when the server can't be told now.
    await request("POST", "/auth/logout").catch(() => undefined);
    await session.signOut();
    forgetShared();
    forgetAll();
    return { to: "/login" };
  }),
  same(
    "POST /forgot-password",
    "POST /auth/forgot-password",
    "auth.forgotPassword.sent"
  ),
  same(
    "POST /verify-email/resend",
    "POST /auth/verify-email/resend",
    "auth.verifyEmail.resent"
  ),
  action("POST /terms/accept", async () => {
    await request("POST", "/terms/accept");
    return { to: session.takeReturnTo() };
  }),
  action("POST /account/reopen", async () => {
    await request("POST", "/account/reopen");
    return { to: "/chats", success: "account.closed.reopened" };
  }),
  action("POST /locale", async ({ data }) => {
    const locale: Locale = data.locale === "ar" ? "ar" : "en";
    if (session.token) {
      await request("PATCH", "/settings/account", { body: { locale } });
    }
    session.setLocale(locale);
    return undefined;
  }),
];

const CHATS: Action[] = [
  action("POST /chats", async () => {
    const { conversationId } = await request<{ conversationId: string }>(
      "POST",
      "/conversations"
    );
    return { to: `/chats/${conversationId}` };
  }),
  action("POST /chats/:id/messages", async ({ data, params }) => {
    await sendOnce(`${params.id} ${data.text}`, (clientMessageId) =>
      request("POST", `/conversations/${params.id}/messages`, {
        body: { ...data, clientMessageId },
      })
    );
    return undefined;
  }),
  action(
    "POST /chats/:id/files",
    async ({ data, form, onUploadProgress, params }) => {
      const body = form ?? new FormData();
      const file = body.get("file");
      const key =
        file instanceof File
          ? `${file.name} ${file.size} ${file.lastModified}`
          : "";
      await sendOnce(
        `${params.id} ${key} ${data.caption}`,
        (clientMessageId) => {
          body.set("clientMessageId", clientMessageId);
          return request("POST", `/conversations/${params.id}/files`, {
            body,
            onUploadProgress,
          });
        }
      );
      return undefined;
    }
  ),
  same("PUT /chats/:id/thinking", "PUT /conversations/{id}/thinking"),
];

const WORK: Action[] = [
  same("POST /approvals/:id/decide", "POST /approvals/{id}/decide"),
  same("POST /approvals/:id/withdraw", "POST /approvals/{id}/withdraw"),
  same("POST /tasks/goals", "POST /goals", "tasks.goals.saved"),
  same("PATCH /tasks/goals/:id", "PATCH /goals/{id}", "tasks.goals.saved"),
  same(
    "POST /tasks/:id/pause",
    "POST /tasks/{id}/pause",
    "tasks.actions.saved"
  ),
  same(
    "POST /tasks/:id/resume",
    "POST /tasks/{id}/resume",
    "tasks.actions.saved"
  ),
  same(
    "POST /tasks/:id/cancel",
    "POST /tasks/{id}/cancel",
    "tasks.actions.saved"
  ),
  same(
    "POST /tasks/:id/request-approval",
    "POST /tasks/{id}/request-approval",
    "tasks.actions.requestApprovalSaved"
  ),
  same(
    "POST /tasks/ideas/refresh",
    "POST /ideas/refresh",
    "tasks.ideas.refreshQueued"
  ),
  same(
    "POST /tasks/ideas/:id/start",
    "POST /ideas/{id}/start",
    "tasks.ideas.started"
  ),
  same(
    "POST /tasks/ideas/:id/dismiss",
    "POST /ideas/{id}/dismiss",
    "tasks.ideas.dismissed"
  ),
  same(
    "POST /tasks/ideas/:id/snooze",
    "POST /ideas/{id}/snooze",
    "tasks.ideas.snoozed"
  ),

  same("POST /schedule/reminders", "POST /reminders", "schedule.saved"),
  same(
    "PATCH /schedule/reminders/:id",
    "PATCH /reminders/{id}",
    "schedule.saved"
  ),
  same(
    "POST /schedule/reminders/:id/cancel",
    "POST /reminders/{id}/cancel",
    "schedule.saved"
  ),
  same(
    "POST /schedule/reminders/:id/snooze",
    "POST /reminders/{id}/snooze",
    "schedule.saved"
  ),
  same(
    "POST /schedule/monitors/:id/stop",
    "POST /monitors/{id}/stop",
    "schedule.saved"
  ),
  same(
    "POST /schedule/monitors/:id/extend",
    "POST /monitors/{id}/extend",
    "schedule.saved"
  ),
  same("POST /schedule/digest", "POST /digest", "schedule.monitor.digestSaved"),
  same(
    "POST /schedule/suggestions/:id/accept",
    "POST /suggestions/{id}/accept",
    "schedule.suggestion.acceptFlash"
  ),
  same(
    "POST /schedule/suggestions/:id/dismiss",
    "POST /suggestions/{id}/dismiss",
    "schedule.suggestion.dismissFlash"
  ),

  same("POST /feed", "PUT /feed", "feed.saved"),
  same("POST /feed/status", "POST /feed/status", "feed.saved"),
  same("POST /feed/refresh", "POST /feed/refresh", "feed.refreshQueued"),
  action("POST /feed/items/:id/discuss", async ({ params }) => {
    const { conversationId } = await request<{ conversationId: string }>(
      "POST",
      `/feed/items/${params.id}/discuss`
    );
    return { to: `/chats/${conversationId}` };
  }),
];

const MEMORY: Action[] = [
  // The whole file is "memory" here, and a list of changes in the API.
  action("PUT /assistant/files/memory", async ({ data }) => {
    await request("POST", "/memories/changes", { body: data });
    return;
  }),
  same(
    "PUT /assistant/files/:kind",
    "PUT /settings/assistant/documents/{kind}"
  ),
  same(
    "POST /assistant/files/:kind/versions/:id/restore",
    "POST /settings/assistant/documents/{kind}/versions/{id}/restore"
  ),
  same("POST /assistant/welcome", "POST /settings/assistant/welcome"),
  same(
    "POST /assistant/welcome/drafts/:id",
    "POST /settings/assistant/welcome/drafts/{id}"
  ),
  same("PATCH /memory/auto-memory", "PATCH /memories/auto"),
  same(
    "PATCH /memory/pending/:id/confirm",
    "PATCH /memories/pending/{id}/confirm"
  ),
  same("DELETE /memory/pending/:id", "DELETE /memories/pending/{id}"),
  action("POST /memory/import", async ({ data }) => {
    const { id } = await request<Schema<"MemoryImport">>(
      "POST",
      "/memory-imports",
      {
        body: data,
      }
    );
    return { to: `/memory/import/${id}` };
  }),
  action("POST /memory/import/:id/select", async ({ data, params }) => {
    const { savedCount } = await request<{ savedCount: number }>(
      "POST",
      `/memory-imports/${params.id}/select`,
      { body: data }
    );
    return {
      to: "/memory",
      success: "app.memoryImported",
      successValues: { count: savedCount },
    };
  }),
  action("DELETE /memory/import/:id", async ({ params }) => {
    await request("DELETE", `/memory-imports/${params.id}`);
    return { to: "/memory/import" };
  }),
  same("PATCH /memory/:id", "PATCH /memories/{id}"),
  same("DELETE /memory/:id", "DELETE /memories/{id}"),

  action("POST /memory/:id/forget", async ({ params }) => {
    await request("POST", "/erasures", {
      body: { scope: "item", memoryId: params.id },
    });
    return undefined;
  }),
  action("POST /privacy/forget/topic", ({ data, from }) =>
    previewErasure({ ...data, scope: "topic" }, from)
  ),
  action("POST /privacy/forget/conversation/:id", ({ from, params }) =>
    previewErasure({ scope: "conversation", conversationId: params.id }, from)
  ),
  action("POST /privacy/forget/file", ({ data }) =>
    previewErasure({ ...data, scope: "file" })
  ),
  action("POST /settings/privacy/erase-everything", ({ data, from }) =>
    previewErasure({ ...data, scope: "everything" }, from)
  ),
  action("POST /privacy/forget/:id/confirm", async ({ from, params }) => {
    const { scope } = await request<{ scope: string }>(
      "POST",
      `/erasures/${params.id}/confirm`
    );
    if (scope === "conversation") {
      return { to: "/chats" };
    }
    return from.startsWith("/chats") ? undefined : { to: "/memory" };
  }),
  action("POST /privacy/forget/:id/cancel", async ({ from, params }) => {
    await request("POST", `/erasures/${params.id}/cancel`);
    // The preview is gone with the request it belonged to.
    return from.startsWith("/privacy/forget") ? { to: "/memory" } : undefined;
  }),
];

const VAULT: Action[] = [
  action("POST /vault/files", async ({ form, onUploadProgress }) => {
    await request("POST", "/vault/files", {
      body: form ?? new FormData(),
      onUploadProgress,
    });
    return undefined;
  }),
  same("PATCH /vault/files/:id", "PATCH /vault/files/{id}"),
  same("PATCH /vault/files/:id/move", "POST /vault/files/{id}/move"),
  same("DELETE /vault/files/:id", "DELETE /vault/files/{id}"),
  same("POST /vault/files/:id/restore", "POST /vault/files/{id}/restore"),
  same("POST /vault/files/:id/transfer", "POST /vault/files/{id}/transfer"),
  same(
    "POST /vault/files/:id/understand-retry",
    "POST /vault/files/{id}/understand-retry"
  ),
  same("POST /vault/folders", "POST /vault/folders"),
  same("PATCH /vault/folders/:id", "PATCH /vault/folders/{id}"),
  same("PATCH /vault/folders/:id/move", "POST /vault/folders/{id}/move"),
  same("DELETE /vault/folders/:id", "DELETE /vault/folders/{id}"),
  same("POST /vault/locations", "POST /vault/locations"),
  same(
    "POST /vault/locations/:id/default",
    "POST /vault/locations/{id}/default"
  ),
  same(
    "POST /vault/locations/:id/disconnect",
    "POST /vault/locations/{id}/disconnect"
  ),
  same("POST /vault/transfers/:id/resume", "POST /vault/transfers/{id}/resume"),
  same("PATCH /vault/deep-search", "PATCH /vault/deep-search"),
  action("POST /vault/download-all", async () => {
    const { token } = await request<{ token: string }>(
      "POST",
      "/vault/download-all"
    );
    return { to: `/vault?downloadAll=${encodeURIComponent(token)}` };
  }),
];

const SPACES: Action[] = [
  same("POST /spaces", "POST /spaces", "spaces.created"),
  same("PATCH /spaces/:id", "PATCH /spaces/{id}", "spaces.updated"),
  action("DELETE /spaces/:id", async ({ from, params }) => {
    await request("DELETE", `/spaces/${params.id}`);
    return {
      success: "spaces.deleted",
      to: from === `/spaces/${params.id}` ? "/spaces" : undefined,
    };
  }),
  same("POST /spaces/:id/items", "POST /spaces/{id}/items", "spaces.itemAdded"),
  same(
    "POST /spaces/:id/items/remove",
    "POST /spaces/{id}/items/remove",
    "spaces.itemRemoved"
  ),
  action("POST /spaces/:id/chats", async ({ params }) => {
    const { conversationId } = await request<{ conversationId: string }>(
      "POST",
      `/spaces/${params.id}/chats`
    );
    return { to: `/chats/${conversationId}` };
  }),

  same(
    "PATCH /connections/:id/access-level",
    "PATCH /connections/{id}/access-level",
    "connections.accessLevelSaved"
  ),
  action("POST /connections/:id/disconnect", async ({ data, params }) => {
    const { stoppedTasks, stoppedMonitors } = await request<{
      stoppedMonitors: string[];
      stoppedTasks: string[];
    }>("POST", `/connections/${params.id}/disconnect`, {
      body: { eraseMemories: data.eraseMemories === "1" },
    });
    const comma = session.locale === "ar" ? "، " : ", ";
    return {
      success: "connections.disconnected",
      successValues: {
        tasks: stoppedTasks.join(comma),
        monitors: stoppedMonitors.join(comma),
      },
    };
  }),
  same(
    "POST /connections/:id/permissions",
    "POST /connections/{id}/permissions",
    "connections.permissionSaved"
  ),
  same(
    "DELETE /connections/:id/permissions",
    "DELETE /connections/{id}/permissions",
    "connections.permissionSaved"
  ),
];

const SETTINGS: Action[] = [
  same("PATCH /settings/account", "PATCH /settings/account", "settings.saved"),
  same(
    "POST /settings/account/pause",
    "POST /settings/account/pause",
    "settings.account.lifecycle.paused"
  ),
  same(
    "POST /settings/account/resume",
    "POST /settings/account/resume",
    "settings.account.lifecycle.resumed"
  ),
  same("POST /settings/account/close", "POST /settings/account/close"),
  same(
    "POST /settings/account/email",
    "POST /settings/account/email",
    "settings.account.emailChangeRequested"
  ),
  same("POST /settings/reauth", "POST /auth/reauth", "auth.reauth.confirmed"),

  same(
    "POST /settings/security/password",
    "POST /settings/security/password",
    "settings.security.passwordChanged"
  ),
  action("POST /settings/security/2fa/setup", async () => {
    oneTime.showSetup(await request("POST", "/settings/security/2fa/setup"));
    return undefined;
  }),
  action("POST /settings/security/2fa/confirm", async ({ data }) => {
    const { recoveryCodes } = await request<{ recoveryCodes: string[] }>(
      "POST",
      "/settings/security/2fa/confirm",
      { body: data }
    );
    oneTime.showRecoveryCodes(recoveryCodes);
    return { success: "settings.security.twoFactorEnabled" };
  }),
  action("POST /settings/security/2fa/recovery-codes", async () => {
    const { recoveryCodes } = await request<{ recoveryCodes: string[] }>(
      "POST",
      "/settings/security/2fa/recovery-codes"
    );
    oneTime.showRecoveryCodes(recoveryCodes);
    return { success: "settings.security.recoveryCodesRegenerated" };
  }),
  same(
    "DELETE /settings/security/2fa",
    "DELETE /settings/security/2fa",
    "settings.security.twoFactorDisabled"
  ),
  same(
    "DELETE /settings/security/passkeys/:id",
    "DELETE /settings/security/passkeys/{id}",
    "settings.security.passkeyRemoved"
  ),
  same(
    "DELETE /settings/security/devices/:id",
    "DELETE /settings/security/devices/{id}",
    "settings.security.deviceRevoked"
  ),
  same(
    "POST /settings/security/devices/revoke-others",
    "POST /settings/security/devices/revoke-others",
    "settings.security.otherDevicesRevoked"
  ),
  action("POST /settings/security/vault-key/rotate", async ({ data }) => {
    const { alreadyRotating, resumed } = await request<{
      alreadyRotating: boolean;
      resumed: boolean;
    }>("POST", "/settings/security/vault-key/rotate", { body: data });
    if (resumed) {
      return { success: "settings.security.vaultKey.rotationResumed" };
    }
    return {
      success: alreadyRotating
        ? "settings.security.vaultKey.rotationAlreadyRunning"
        : "settings.security.vaultKey.rotationStarted",
    };
  }),

  same(
    "PATCH /settings/assistant",
    "PATCH /settings/assistant",
    "settings.saved"
  ),
  same("PATCH /settings/appearance", "PATCH /settings/appearance"),
  same(
    "POST /settings/approvals",
    "POST /settings/approvals",
    "settings.approvals.created"
  ),
  same(
    "DELETE /settings/approvals/:id",
    "DELETE /settings/approvals/{id}",
    "settings.approvals.cancelled"
  ),
  same(
    "POST /settings/secrets",
    "POST /settings/secrets",
    "settings.secrets.created"
  ),
  action("PATCH /settings/secrets/:id", async ({ data, params }) => {
    // A blank value means "leave it as it is", as on the site.
    if (typeof data.value === "string" && data.value.trim()) {
      await request("PATCH", `/settings/secrets/${params.id}`, { body: data });
    }
    return { success: "settings.secrets.rotated" };
  }),
  same(
    "DELETE /settings/secrets/:id",
    "DELETE /settings/secrets/{id}",
    "settings.secrets.deleted"
  ),
  action("POST /settings/channels/telegram/link-code", async () => {
    oneTime.showLinkCode(
      await request("POST", "/settings/channels/telegram/link-code")
    );
    return undefined;
  }),
  same(
    "DELETE /settings/channels/telegram/:id",
    "DELETE /settings/channels/telegram/{id}",
    "settings.channels.telegram.unlinked"
  ),
  same(
    "PATCH /settings/privacy/auto-memory",
    "PATCH /settings/privacy/auto-memory"
  ),
  same(
    "PATCH /settings/privacy/retention",
    "PATCH /settings/privacy/retention",
    "settings.privacy.retention.saved"
  ),
  same("POST /settings/privacy/export", "POST /settings/privacy/export"),
];

const ACTIONS = [
  ...SIGN_IN,
  ...CHATS,
  ...WORK,
  ...MEMORY,
  ...VAULT,
  ...SPACES,
  ...SETTINGS,
];

const matchers = new Map(
  (["POST", "PUT", "PATCH", "DELETE"] as const).map((method) => [
    method as Method,
    createMatcher(ACTIONS.filter((entry) => entry.method === method)),
  ])
);

export function findAction(method: Method, path: string) {
  return matchers.get(method)?.(path) ?? null;
}
