import { invoke, isTauri } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { ApiError, request } from "@/gateway/api";
import type { Schema } from "@/gateway/contract";
import { session as account } from "@/gateway/session";
import { me } from "@/gateway/shared";
import { plainText } from "@/live/plain_text";
import { liveStream } from "@/live/stream";
import {
  SIGN_ASK,
  SIGN_HAPPENED,
  SIGN_STATE,
  type SignActivity,
  type SignButton,
  type SignState,
} from "@/sign/state";

type Session = Schema<"ScreenControlSession">;

const ROUTE = "/screen-control";
/** Long enough to read that it is over. */
const GOODBYE_MS = 5000;
const RETRY_MS = 3000;
/** Long enough to read a message on the island. */
const MESSAGE_MS = 8000;

let shown: SignState | null = null;
let current: string | null = null;
let closing: ReturnType<typeof setTimeout> | undefined;
let hiding: ReturnType<typeof setTimeout> | undefined;
/** The newest message the island knows of, by the server's clock. */
let lastMessageAt = 0;
/** The user has the mouse, whatever the server says, until they give it back. */
let taken: "touched" | "yours" | null = null;
/** Stopped here. The server may not know yet, so its word on them doesn't count. */
const stopped = new Set<string>();
/** One thing at a time, in the order it happened. */
let last: Promise<unknown> = Promise.resolve();

function inOrder<T>(work: () => Promise<T>): Promise<T> {
  const next = last.then(work, work);
  last = next.catch(() => undefined);
  return next;
}

function show(change: Partial<SignState>): void {
  if (shown) {
    shown = { ...shown, locale: account.locale, ...change };
    emitTo("sign", SIGN_STATE, shown);
    emitTo("pointer", SIGN_STATE, shown);
  }
}

/** What it does goes to the island. A step without words of its own keeps the last. */
export function showActivity(activity: SignActivity): void {
  show({
    activity: { ...activity, note: activity.note ?? shown?.activity.note },
  });
}

/** While it controls the device, the island tells what a notification would. */
export function isControlling(): boolean {
  return current !== null;
}

/** A message in the chat, from the user or the assistant, shows on the island. */
async function showMessages(conversationId: string): Promise<void> {
  const { messages } = await request<{ messages: Schema<"Message">[] }>(
    "GET",
    `/conversations/${conversationId}/messages`
  );
  const message = messages.at(-1);
  const at = Date.parse(message?.createdAt ?? "");
  const text = plainText(message?.content ?? "");
  if (!(message && text && at > lastMessageAt)) {
    return;
  }
  lastMessageAt = at;
  show({ message: { isFromUser: message.role === "user", text } });
  clearTimeout(hiding);
  hiding = setTimeout(() => show({ message: null }), MESSAGE_MS);
}

async function close(): Promise<void> {
  shown = null;
  await invoke("close_sign");
}

async function end(): Promise<void> {
  if (!current) {
    return;
  }
  current = null;
  await invoke("end_screen_control");
  if (!account.token) {
    await close();
    return;
  }
  show({ isOffline: false, kind: "ended" });
  closing = setTimeout(() => inOrder(close), GOODBYE_MS);
}

function kindOf(status: Session["status"]): SignState["kind"] {
  if (status === "waiting_approval") {
    return "approval";
  }
  return taken ?? (status === "paused" ? "step" : "running");
}

/** The server still runs it, so when this clock says it is over, the clock is wrong. */
function endOf({ startedAt, expiresAt }: Session): number {
  const whole = Date.parse(expiresAt) - Date.parse(startedAt);
  const left = Date.parse(expiresAt) - Date.now();
  return Date.now() + (left > 0 && left < whole ? left : whole);
}

/** A new folder of a work session: `2026-12-30 14-05`, in the user's own time. */
function folderName(startedAt: string): string {
  const date = new Date(startedAt);
  const two = (part: number) => String(part).padStart(2, "0");
  const day = [
    date.getFullYear(),
    two(date.getMonth() + 1),
    two(date.getDate()),
  ].join("-");
  return `${day} ${two(date.getHours())}-${two(date.getMinutes())}`;
}

async function display(session: Session): Promise<void> {
  clearTimeout(closing);
  if (current !== session.id) {
    shown = null;
    taken = null;
    lastMessageAt = Date.parse(session.startedAt);
  }
  const endsAt = shown?.endsAt ?? endOf(session);
  shown = {
    activity: shown?.activity ?? { type: "thinking" },
    assistant:
      (me.last ?? (await me.get().catch(() => null)))?.assistant ?? null,
    endsAt,
    goal: session.goal,
    isOffline: false,
    kind: kindOf(session.status),
    locale: account.locale,
    message: shown?.message ?? null,
    session: session.kind,
  };
  await invoke("show_screen_control", {
    told: {
      folder: session.folder,
      isRunning: session.status === "running",
      kind: session.kind,
      name: folderName(session.startedAt),
      seconds: Math.max(0, (endsAt - Date.now()) / 1000),
      session: session.id,
    },
  });
  current = session.id;
  show({});
}

async function read(): Promise<void> {
  const { session } = account.token
    ? await request<{ session: Session | null }>("GET", `${ROUTE}/session`)
    : { session: null };
  if (session && !stopped.has(session.id)) {
    await display(session);
  } else {
    await end();
  }
}

/** Reads the session again. A server from before screen control has none. */
export function followSession(): Promise<void> {
  return inOrder(read).catch(() => undefined);
}

/** The first command can be here before the news of its session, or of an approval. */
export async function sessionIsShown(): Promise<void> {
  await (current ? last : followSession());
}

/** Until the server knows, or has ended it by itself. */
async function tellStopped(id: string): Promise<void> {
  try {
    await request("POST", `${ROUTE}/sessions/${id}/stop`);
  } catch (error) {
    if (!(error instanceof ApiError && error.status < 500)) {
      setTimeout(() => tellStopped(id), RETRY_MS);
    }
  }
}

async function takeMouse(kind: "touched" | "yours"): Promise<void> {
  taken = kind;
  show({ kind });
  // When this is lost, the refused command says the same.
  await request("POST", `${ROUTE}/sessions/${current}/pause`).catch(
    () => undefined
  );
}

async function giveMouseBack(): Promise<void> {
  try {
    await request("POST", `${ROUTE}/sessions/${current}/resume`);
    await invoke("give_mouse_back");
    taken = null;
    show({ isOffline: false, kind: "running" });
  } catch {
    show({ isOffline: true });
  }
  await read().catch(() => undefined);
}

function onHappened(what: SignButton | "touched"): void {
  const id = current;
  if (what === "chat") {
    invoke("open_from_tray", { to: "/chats" });
  } else if (!id) {
    return;
  } else if (what === "stop") {
    // The native side has stopped already.
    stopped.add(id);
    tellStopped(id);
    inOrder(end);
  } else if (what === "resume") {
    inOrder(giveMouseBack);
  } else {
    inOrder(() => takeMouse(what === "touched" ? "touched" : "yours"));
  }
}

/** The sign of a screen control session on this device (P026 SCN-12, SCN-13). */
export function startSessionSign(): void {
  if (!isTauri()) {
    return;
  }
  listen<SignButton | "touched">(SIGN_HAPPENED, ({ payload }) =>
    onHappened(payload)
  );
  listen(SIGN_ASK, () => show({}));
  liveStream.listen(({ type, area, conversationId }) => {
    if (type === "conversation.changed" && conversationId && current) {
      showMessages(conversationId).catch(() => undefined);
    }
    if (type === "account.changed" && area === "screen_control") {
      followSession();
    }
  });
}
