import { router } from "@inertiajs/core";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { request } from "@/gateway/api";
import type { Schema } from "@/gateway/contract";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { me } from "@/gateway/shared";
import { openSettings } from "@/window/settings";
import { chatLabel } from "~/components/chats/chat_label";
import { ANSWER, ASK, GO, READY, SETTINGS, type TrayState } from "./state";

/** The main chat, and the ones used last. */
const CHATS = 4;

function lastUsed(chats: Schema<"ConversationSummary">[]) {
  const others = chats
    .filter(({ kind, lastActivityAt }) => kind !== "main" && lastActivityAt)
    .sort((a, b) =>
      String(b.lastActivityAt).localeCompare(String(a.lastActivityAt))
    );
  return [...chats.filter(({ kind }) => kind === "main"), ...others].slice(
    0,
    CHATS
  );
}

export async function readTrayState(): Promise<TrayState> {
  const { locale } = session;
  const state: TrayState = {
    approvals: 0,
    assistant: null,
    chats: [],
    isSignedIn: session.token !== null,
    locale,
  };
  if (!session.token) {
    return state;
  }
  // Each part alone: without the internet, the panel still opens the app.
  const [mine, chats, sidebar] = await Promise.all([
    me.get().catch(() => me.last),
    request<Schema<"ConversationSummary">[]>("GET", "/conversations").catch(
      () => []
    ),
    request<Schema<"ChatSidebar">>("GET", "/conversations/sidebar").catch(
      () => null
    ),
  ]);
  return {
    ...state,
    approvals: sidebar?.pendingApprovalsCount ?? 0,
    assistant: mine?.assistant ?? null,
    chats: lastUsed(chats).map((chat) => ({
      id: chat.id,
      preview: chat.lastMessagePreview,
      title: chatLabel(chat, (key) => translate(locale, key)),
    })),
  };
}

function nameMenu(): void {
  const text = (name: string) => translate(session.locale, `app.tray.${name}`);
  invoke("set_tray_texts", {
    open: text("open"),
    settings: text("settings"),
    quit: text("quit"),
  });
}

/** The app's window answers the tray: its panel, and its menu. */
export function startTray(): void {
  if (!isTauri()) {
    return;
  }
  nameMenu();
  new MutationObserver(nameMenu).observe(document.documentElement, {
    attributeFilter: ["lang"],
  });
  listen(ASK, async () => emitTo("tray", ANSWER, await readTrayState())).then(
    () => emitTo("tray", READY)
  );
  listen<string>(GO, ({ payload }) => {
    if (payload === SETTINGS) {
      openSettings();
    } else {
      router.visit(payload);
    }
  });
}
