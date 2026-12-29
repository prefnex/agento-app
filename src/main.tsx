import "./site/inertia/css/app.css";
import { http, router } from "@inertiajs/core";
import { createRoot } from "react-dom/client";
import {
  ConnectScreen,
  ServerNote,
  UnreachableScreen,
} from "@/connect/connect_screen";
import { OfflineError } from "@/gateway/api";
import { gateway, type InertiaPage, visit } from "@/gateway/client";
import { loadMessages } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { startLive } from "@/live/refresh";
import {
  finishSignInFromLaunch,
  listenForBrowser,
} from "@/platform/browser_flows";
import { handleLinks } from "@/platform/downloads";
import { loadPreviews } from "@/platform/previews";
import { applyLastTheme, rememberGuestMode } from "@/platform/theme";

/** An address built into the app, for someone who ships it for one server. */
const DEFAULT_INSTANCE: string = import.meta.env.VITE_DEFAULT_INSTANCE ?? "";

function restart(): void {
  window.location.replace("/");
}

async function changeServer(): Promise<void> {
  await session.disconnect();
  restart();
}

function setLanguage(): void {
  document.documentElement.lang = session.locale;
  document.documentElement.dir = session.locale === "ar" ? "rtl" : "ltr";
}

/** The site's page arrives inside its HTML. Here it is put there first. */
async function openScreens(page: InertiaPage): Promise<void> {
  const data = document.createElement("script");
  data.type = "application/json";
  data.dataset.page = "app";
  data.textContent = JSON.stringify(page);
  const app = document.createElement("div");
  app.id = "app";
  document.body.replaceChildren(data, app);

  const note = document.createElement("div");
  document.body.append(note);
  const noteRoot = createRoot(note);
  const showNote = ({
    props,
    component,
  }: Pick<InertiaPage, "component" | "props">) => {
    const isGuest = !props.user && component.startsWith("auth/");
    noteRoot.render(isGuest ? <ServerNote onChange={changeServer} /> : null);
  };
  router.on("navigate", ({ detail }) => showNote(detail.page));
  router.on("success", ({ detail }) => showNote(detail.page));

  http.setClient(gateway);
  startLive();
  handleLinks();
  loadPreviews();
  rememberGuestMode(() => !session.token);
  await listenForBrowser(() => router.visit("/chats"));
  await import("~/app");
  showNote(page);
}

async function start(): Promise<void> {
  applyLastTheme();
  setLanguage();
  await loadMessages(session.locale);
  if (!session.instance && DEFAULT_INSTANCE) {
    session.connect(DEFAULT_INSTANCE);
  }

  const root = document.createElement("div");
  if (!session.instance) {
    document.body.replaceChildren(root);
    createRoot(root).render(<ConnectScreen onConnected={restart} />);
    return;
  }

  try {
    await session.load();
    await finishSignInFromLaunch();
    const { pathname, search } = window.location;
    const page = await visit(pathname + search);
    setLanguage();
    await openScreens(page);
  } catch (error) {
    if (!(error instanceof OfflineError)) {
      throw error;
    }
    document.body.replaceChildren(root);
    createRoot(root).render(
      <UnreachableScreen
        onChange={changeServer}
        onRetry={() => window.location.reload()}
      />
    );
  }
}

start();
