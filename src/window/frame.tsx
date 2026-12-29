import "./window.css";
import { DirectionProvider } from "@base-ui/react/direction-provider";
import { isTauri } from "@tauri-apps/api/core";
import { type as systemType } from "@tauri-apps/plugin-os";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ContextMenu } from "./context_menu";
import { WindowBar } from "./window_bar";

/**
 * What belongs to the window and not to a screen. It stays while the screens
 * change, and is there before the first one.
 */
export const frame = document.createElement("div");

export function openFrame(): void {
  const hasBar = isTauri();
  if (hasBar) {
    document.documentElement.dataset.windowBar = "";
    document.documentElement.dataset.system = systemType();
  }
  document.body.append(frame);
  createRoot(frame).render(
    <StrictMode>
      <DirectionProvider
        direction={document.documentElement.dir === "rtl" ? "rtl" : "ltr"}
      >
        {hasBar ? (
          <>
            <WindowBar />
            <div data-window-part="corner-start" />
            <div data-window-part="corner-end" />
            <div data-window-part="edge" />
          </>
        ) : null}
        <ContextMenu />
      </DirectionProvider>
    </StrictMode>
  );
}
