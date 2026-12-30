import "../site/inertia/css/app.css";
import "./sign.css";
import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect } from "react";
import { createRoot } from "react-dom/client";
import { loadMessages } from "@/gateway/messages";
import { applyLastTheme } from "@/platform/theme";
import { Bar } from "./bar";
import { Pointer } from "./pointer";
import { SIGN_ASK, SIGN_STATE, type SignState } from "./state";

const isPointer = getCurrentWindow().label === "pointer";
const root = document.documentElement;

function Sign({ state }: { state: SignState }) {
  // Only what is on screen counts as shown: the commands wait for this.
  useEffect(() => {
    invoke("sign_is_drawn");
  }, []);
  return isPointer ? (
    <Pointer state={state} />
  ) : (
    <div className="flex h-dvh items-center px-3 pb-2">
      <Bar state={state} />
    </div>
  );
}

const container = document.createElement("div");
document.body.append(container);
const view = createRoot(container);

listen<SignState>(SIGN_STATE, async ({ payload }) => {
  applyLastTheme();
  await loadMessages(payload.locale);
  root.lang = payload.locale;
  root.dir = payload.locale === "ar" ? "rtl" : "ltr";
  view.render(<Sign state={payload} />);
}).then(() => emitTo("main", SIGN_ASK));

document.addEventListener("contextmenu", (event) => event.preventDefault());
