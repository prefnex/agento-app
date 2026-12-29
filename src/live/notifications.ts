import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { request } from "@/gateway/api";
import type { Schema } from "@/gateway/contract";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { me } from "@/gateway/shared";
import { chatLabel } from "~/components/chats/chat_label";
import { liveStream } from "./stream";

type Chat = Schema<"ConversationSummary">;
type Message = Schema<"Message">;

const LONGEST_BODY = 200;

/** One stay in the tray. Times are the server's. */
interface Stay {
  /** What came before it was on screen. */
  since: number;
  /** Checks run one after the other, so nothing is told twice. */
  work: Promise<void>;
}

let stay: Stay | null = null;

const time = (value: string | null) => (value ? Date.parse(value) : 0);
const readChats = () => request<Chat[]>("GET", "/conversations");
const newest = (chats: Chat[], from: number) =>
  Math.max(from, ...chats.map((chat) => time(chat.lastActivityAt)));

/** A notification shows plain text: the reply without its Markdown. */
export function plainText(markdown: string): string {
  const text = markdown
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/^\s*(?:```.*|#{1,6}\s+|>\s?|[-*+]\s+)/gm, "")
    .replace(/(\*\*|__|~~|`)/g, "")
    .replace(/\s+/g, " ")
    .trim();
  const characters = [...text];
  return characters.length > LONGEST_BODY
    ? `${characters.slice(0, LONGEST_BODY).join("").trimEnd()}…`
    : text;
}

/** The assistant's last message after `since`, if it wrote any. */
export function newReply(messages: Message[], since: number): Message | null {
  return (
    messages.findLast(
      ({ role, createdAt }) => role === "assistant" && time(createdAt) > since
    ) ?? null
  );
}

async function tell(chat: Chat, message: Message): Promise<void> {
  const { locale } = session;
  const text = (key: string) => translate(locale, key);
  const assistant = (me.last ?? (await me.get())).assistant?.name ?? "Agento";
  const isApproval = message.card?.type === "approval";
  await invoke("notify", {
    title:
      chat.kind === "main"
        ? assistant
        : `${assistant} · ${chatLabel(chat, text)}`,
    body:
      plainText(message.content ?? "") ||
      text(isApproval ? "app.tray.approvals" : "app.newMessage"),
    to: `/chats/${chat.id}`,
  });
}

async function check(during: Stay): Promise<void> {
  const chats = await readChats();
  const { since } = during;
  // A channel, such as Telegram, notifies about its own chats.
  const changed = chats.filter(
    ({ kind, lastActivityAt }) =>
      kind !== "channel" && time(lastActivityAt) > since
  );
  for (const chat of changed) {
    const { messages } = await request<{ messages: Message[] }>(
      "GET",
      `/conversations/${chat.id}/messages`
    );
    const reply = newReply(messages, since);
    // The window can be back by now, with the reply on screen.
    if (reply && stay === during) {
      await tell(chat, reply);
    }
  }
  during.since = newest(chats, since);
}

/** After a change in a chat, or a gap in the connection that may hide one. */
export function notifyOfReplies(): void {
  const during = stay;
  if (during && session.token) {
    during.work = during.work.then(() => check(during)).catch(() => undefined);
  }
}

function startStay(): void {
  const next: Stay = { since: Date.now(), work: Promise.resolve() };
  if (session.token) {
    next.work = readChats().then(
      (chats) => {
        next.since = newest(chats, 0);
      },
      () => undefined
    );
  }
  stay = next;
}

/** While the window is closed to the tray, a reply is a system notification. */
export function startNotifications(): void {
  if (!isTauri()) {
    return;
  }
  listen<boolean>("window:shown", ({ payload: isShown }) => {
    if (isShown) {
      stay = null;
    } else {
      startStay();
    }
  });
  liveStream.listen(({ type }) => {
    if (type === "conversation.changed") {
      notifyOfReplies();
    }
  });
}
