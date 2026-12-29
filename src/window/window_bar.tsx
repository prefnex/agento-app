import { getCurrentWindow } from "@tauri-apps/api/window";
import { type as systemType } from "@tauri-apps/plugin-os";
import { type MouseEvent, useEffect, useRef, useState } from "react";
import { Mark } from "@/connect/mark";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";

const appWindow = getCurrentWindow();
const DOUBLE_CLICK_MS = 400;
/** macOS keeps its own three buttons, drawn over the bar. */
const isMac = systemType() === "macos";

const ICONS = {
  minimize: "M2.5 6h7",
  maximize: "M2.5 2.5h7v7h-7z",
  restore: "M2 4h6v6H2zM4 4V2h6v6H8",
  close: "M2.5 2.5l7 7M9.5 2.5l-7 7",
};

function WindowButton({
  action,
  onClick,
}: {
  action: keyof typeof ICONS;
  onClick: () => void;
}) {
  const label = translate(session.locale, `app.window.${action}`);
  return (
    <button
      aria-label={label}
      className={`flex h-full w-11 items-center justify-center text-muted-foreground outline-none transition-colors focus-visible:bg-muted ${
        action === "close"
          ? "hover:bg-destructive hover:text-white"
          : "hover:bg-muted hover:text-foreground"
      }`}
      onClick={onClick}
      tabIndex={-1}
      title={label}
      type="button"
    >
      <svg
        aria-hidden="true"
        className="size-3"
        fill="none"
        stroke="currentColor"
        strokeLinecap="round"
        strokeLinejoin="round"
        strokeWidth="1.2"
        viewBox="0 0 12 12"
      >
        <path d={ICONS[action]} />
      </svg>
    </button>
  );
}

/** The top of the window: move it, and minimize, maximize or close it. */
export function WindowBar() {
  const pressedAt = useRef(0);
  const [isMaximized, setIsMaximized] = useState(false);
  // The language is known only after the account is read.
  const [, setLanguage] = useState(session.locale);

  useEffect(() => {
    const read = () => appWindow.isMaximized().then(setIsMaximized);
    read();
    const stop = appWindow.onResized(read);
    const observer = new MutationObserver(() => setLanguage(session.locale));
    observer.observe(document.documentElement, { attributeFilter: ["lang"] });
    return () => {
      observer.disconnect();
      stop.then((run) => run());
    };
  }, []);

  /**
   * The system takes the pointer when a drag starts, so the web view counts
   * the second press of a double click as a first one.
   */
  function onPress({ button, target }: MouseEvent): void {
    if (
      button !== 0 ||
      (target instanceof Element && target.closest("button"))
    ) {
      return;
    }
    const isSecond = Date.now() - pressedAt.current < DOUBLE_CLICK_MS;
    pressedAt.current = isSecond ? 0 : Date.now();
    if (isSecond) {
      appWindow.toggleMaximize();
    } else {
      appWindow.startDragging();
    }
  }

  return (
    // Left to right in Arabic too: the buttons stay where every window has them.
    // biome-ignore lint/a11y/noStaticElementInteractions: the system has its own keys for this
    <header
      className="glass-regular fixed inset-x-0 top-0 z-100 flex h-(--window-bar) select-none items-center rounded-none border-x-0 border-t-0 border-b"
      dir="ltr"
      onMouseDown={onPress}
    >
      {isMac ? null : (
        <>
          <span className="pointer-events-none flex w-16 shrink-0 justify-center text-foreground">
            <Mark size={18} />
          </span>
          <span className="pointer-events-none font-medium text-muted-foreground text-xs">
            Agento
          </span>
          <div className="ms-auto flex h-full">
            <WindowButton
              action="minimize"
              onClick={() => appWindow.minimize()}
            />
            <WindowButton
              action={isMaximized ? "restore" : "maximize"}
              onClick={() => appWindow.toggleMaximize()}
            />
            <WindowButton action="close" onClick={() => appWindow.close()} />
          </div>
        </>
      )}
    </header>
  );
}
