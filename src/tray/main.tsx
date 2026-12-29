import "../site/inertia/css/app.css";
import "./tray.css";
import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { loadMessages } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { applyLastTheme } from "@/platform/theme";
import { TrayPanel } from "./panel";
import { ANSWER, ASK, READY, type TrayState } from "./state";

type Edge = "bottom" | "top";

const root = document.documentElement;
/** Longer than the app takes to answer, but not a wait anyone notices. */
const FIRST_ANSWER_MS = 600;

const hide = () => invoke("hide_tray_panel");

async function setLanguage({ locale }: TrayState): Promise<void> {
  await loadMessages(locale);
  root.lang = locale;
  root.dir = locale === "ar" ? "rtl" : "ltr";
}

function Tray({ first }: { first: TrayState }) {
  const [state, setState] = useState(first);
  const [edge, setEdge] = useState<Edge>("bottom");
  // Closed, there is nothing to animate, and the next opening starts anew.
  const [isOpen, setIsOpen] = useState(true);

  useEffect(() => {
    const stops = [
      listen<TrayState>(ANSWER, async ({ payload }) => {
        await setLanguage(payload);
        setState(payload);
      }),
      listen<Edge>("tray:open", ({ payload }) => {
        applyLastTheme();
        setEdge(payload);
        setIsOpen(true);
        emitTo("main", ASK);
      }),
    ];
    stops.push(
      listen("tray:close", () => setIsOpen(false)),
      listen(READY, () => emitTo("main", ASK))
    );
    const onKeyDown = ({ key }: KeyboardEvent) => {
      if (key === "Escape") {
        hide();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    invoke<Edge>("show_tray_panel").then(setEdge);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      for (const stop of stops) {
        stop.then((run) => run());
      }
    };
  }, []);

  return (
    <div
      className={`relative flex h-dvh p-4 ${edge === "top" ? "items-start" : "items-end"}`}
      data-edge={edge}
    >
      {/* What looks like the desktop behaves like it. */}
      <button
        aria-hidden="true"
        className="absolute inset-0 cursor-default"
        onClick={hide}
        tabIndex={-1}
        type="button"
      />
      {isOpen ? (
        <div className="relative w-full">
          <TrayPanel state={state} />
        </div>
      ) : null}
    </div>
  );
}

/** What the app answers now, or an empty panel when it takes too long. */
async function firstState(): Promise<TrayState> {
  const answer = new Promise<TrayState>((resolve) => {
    listen<TrayState>(ANSWER, ({ payload }) => resolve(payload)).then(() =>
      emitTo("main", ASK)
    );
  });
  const empty = new Promise<TrayState>((resolve) => {
    setTimeout(
      () =>
        resolve({
          approvals: 0,
          assistant: null,
          chats: [],
          isSignedIn: null,
          locale: session.locale,
        }),
      FIRST_ANSWER_MS
    );
  });
  return await Promise.race([answer, empty]);
}

async function start(): Promise<void> {
  applyLastTheme();
  const first = await firstState();
  await setLanguage(first);
  const container = document.createElement("div");
  document.body.append(container);
  createRoot(container).render(<Tray first={first} />);
}

document.addEventListener("contextmenu", (event) => event.preventDefault());
start();
