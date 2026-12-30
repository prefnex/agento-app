import "./site/inertia/css/app.css";
import { http, router } from "@inertiajs/core";
import { createRoot } from "react-dom/client";
import { ProblemScreen, type ServerProblem } from "@/connect/problem_screen";
import { ApiError, OfflineError } from "@/gateway/api";
import { gateway, type InertiaPage, visit } from "@/gateway/client";
import { loadMessages } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { instance } from "@/gateway/shared";
import { startInstantPages } from "@/live/instant_pages";
import { startNotifications } from "@/live/notifications";
import { startLive } from "@/live/refresh";
import {
  finishSignInFromLaunch,
  listenForBrowser,
} from "@/platform/browser_flows";
import { handleLinks } from "@/platform/downloads";
import { loadPreviews } from "@/platform/previews";
import { applyLastTheme, rememberGuestMode } from "@/platform/theme";
import { startDeviceCommands } from "@/screen_control/commands";
import { startSessionSign } from "@/screen_control/session";
import { startTray } from "@/tray/app_side";
import { frame, openFrame } from "@/window/frame";
import { restWhileHidden } from "@/window/rest";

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
  document.body.replaceChildren(frame, data, app);

  http.setClient(gateway);
  startLive();
  startNotifications();
  startInstantPages();
  startTray();
  startSessionSign();
  startDeviceCommands();
  restWhileHidden();
  handleLinks();
  loadPreviews();
  rememberGuestMode(() => !session.token);
  await listenForBrowser(() => router.visit("/chats"));
  await import("~/app");
}

/** Why the first page could not be read from the server, when that is it. */
function serverProblem(error: unknown): ServerProblem | null {
  if (error instanceof ApiError) {
    return error.status === 404 ? "unsupported" : "unreachable";
  }
  return error instanceof OfflineError ? "unreachable" : null;
}

/** A server older than the app has no API, or another version of it. */
async function checkServer(): Promise<void> {
  const about = await instance.get();
  if (about?.apiVersion !== "v1") {
    throw new ApiError(404, []);
  }
}

async function start(): Promise<void> {
  applyLastTheme();
  setLanguage();
  await loadMessages(session.locale);
  openFrame();
  try {
    await session.load();
    await checkServer();
    await finishSignInFromLaunch();
    const { pathname, search } = window.location;
    const page = await visit(pathname + search);
    setLanguage();
    await openScreens(page);
  } catch (error) {
    const problem = serverProblem(error);
    if (!problem) {
      throw error;
    }
    const root = document.createElement("div");
    document.body.replaceChildren(frame, root);
    createRoot(root).render(<ProblemScreen problem={problem} />);
  }
}

start();
