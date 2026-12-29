import { type Page, router } from "@inertiajs/core";
import { prepare, tellShowing } from "@/gateway/client";
import { forget, recall, remember } from "@/gateway/memory";
import { findPage } from "@/gateway/pages";
import { session } from "@/gateway/session";
import { refresh } from "./refresh";
import { liveStream } from "./stream";

/** Where the rail leads. They are read once the first page is up. */
const MAIN_PAGES = [
  "/tasks",
  "/tasks/ideas",
  "/feed",
  "/spaces",
  "/memory",
  "/vault",
  "/connections",
];

let current: Page | null = null;
let preparedFor: string | null = null;

const here = () => window.location.pathname + window.location.search;

/** One by one, so the page that is open keeps the connection for itself. */
async function prepareMainPages(): Promise<void> {
  for (const page of MAIN_PAGES) {
    await prepare(page);
  }
}

/** The outline of a page is on screen: now read the page itself. */
function fillOutline(): void {
  router.visit(here(), {
    preserveScroll: true,
    replace: true,
    showProgress: false,
  });
}

function onShown(page: Page, isNewAddress: boolean): void {
  current = page;
  if (page.component.startsWith("app/")) {
    if (isNewAddress) {
      fillOutline();
    }
    return;
  }
  const wasKnown = recall(page.url) !== null;
  remember(page);
  if (isNewAddress && wasKnown) {
    // It opened from memory.
    refresh({ now: true });
  }
  if (session.token && preparedFor !== session.token) {
    preparedFor = session.token;
    prepareMainPages();
  }
}

/** A link under the pointer is likely the next page. */
function prepareLink({ target }: Event): void {
  const link = target instanceof Element ? target.closest("a") : null;
  if (link?.href && link.origin === window.location.origin) {
    const url = link.pathname + link.search;
    if (url !== here() && findPage(link.pathname)) {
      prepare(url);
    }
  }
}

/**
 * Pages open at once, as in any app: from what was last seen of them, or as an
 * outline, while the server is asked in the background.
 */
export function startInstantPages(): void {
  let address = "";
  const shown = (page: Page) => {
    const isNewAddress = page.url !== address;
    address = page.url;
    onShown(page, isNewAddress);
  };
  tellShowing(() => current?.component ?? "");
  router.on("navigate", ({ detail }) => shown(detail.page));
  router.on("success", ({ detail }) => shown(detail.page));
  document.addEventListener("pointerover", prepareLink, { passive: true });
  document.addEventListener("focusin", prepareLink);

  liveStream.listen((event) => {
    // New messages of a chat that isn't open: read it again before it is.
    if (event.type === "conversation.changed" && event.conversationId) {
      const url = `/chats/${event.conversationId}`;
      if (url !== here() && recall(url)) {
        forget(url);
        prepare(url);
      }
      if (here() !== "/chats") {
        forget("/chats");
      }
    }
  });
}
