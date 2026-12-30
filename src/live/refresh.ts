import { type Page, router } from "@inertiajs/core";
import { toast } from "sonner";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { expireShared } from "@/gateway/shared";
import { reportScreenControlSupport } from "@/overrides/screen_control";
import { followSession } from "@/screen_control/session";
import { notifyOfReplies } from "./notifications";
import { liveStream } from "./stream";

/** Several changes at once, such as an action with many steps, read once. */
const TOGETHER_MS = 400;
/** Short gaps are normal: a laptop that moved between networks. */
const WORTH_SAYING_MS = 8000;

let current: Page | null = null;
let isVisiting = false;
let refreshTimer: ReturnType<typeof setTimeout> | undefined;
let offlineTimer: ReturnType<typeof setTimeout> | undefined;

/** Reads the open screen again, in place. */
export function refresh({
  now = false,
  ...options
}: {
  except?: string[];
  now?: boolean;
} = {}): void {
  if (!now) {
    expireShared();
  }
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(
    () => {
      if (isVisiting) {
        // It is being read already, but maybe from before the change.
        refresh({ ...options, now });
        return;
      }
      router.reload({
        ...options,
        showProgress: false,
        onNetworkError: () => false,
      });
    },
    now ? 30 : TOGETHER_MS
  );
}

function onEvent({ type }: { type: string }): void {
  const isChat = current?.component.startsWith("chats/") ?? false;
  if (type === "account.changed") {
    // The chat screen follows its own conversation, and keeps older messages it loaded.
    refresh(isChat ? { except: ["history", "olderHistory"] } : {});
  } else if (type === "conversation.changed" && !isChat) {
    refresh();
  }
}

function onStatus(isConnected: boolean): void {
  if (isConnected) {
    clearTimeout(offlineTimer);
    offlineTimer = undefined;
    toast.dismiss("live");
    reportScreenControlSupport();
    followSession();
    return;
  }
  // Counted from the first failure, not from the last try.
  offlineTimer ??= setTimeout(() => {
    if (session.token) {
      toast.loading(translate(session.locale, "app.reconnecting"), {
        id: "live",
        duration: Number.POSITIVE_INFINITY,
      });
    }
  }, WORTH_SAYING_MS);
}

export function startLive(): void {
  router.on("navigate", ({ detail }) => {
    current = detail.page;
    if (!session.token) {
      liveStream.close();
      onStatus(true);
    }
  });
  router.on("start", ({ detail }) => {
    isVisiting ||= !detail.visit.async;
  });
  router.on("finish", ({ detail }) => {
    if (!detail.visit.async) {
      isVisiting = false;
    }
  });
  router.on("networkError", (event) => {
    event.preventDefault();
    toast.error(translate(session.locale, "app.offline"), { id: "offline" });
  });

  liveStream.listen(onEvent);
  liveStream.onStatus = onStatus;
  liveStream.onReconnect = () => {
    refresh();
    notifyOfReplies();
  };
  window.addEventListener("online", () => liveStream.retryNow());
  window.addEventListener("focus", () => {
    liveStream.retryNow();
    // Back from the system's settings, maybe.
    reportScreenControlSupport();
    // The link in the email opened in the browser, and no event says so.
    if (session.token && window.location.pathname === "/verify-email") {
      refresh();
    }
  });
}
