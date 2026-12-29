import { Menu } from "@base-ui/react/menu";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { readText } from "@tauri-apps/plugin-clipboard-manager";
import {
  ArrowLeft,
  ArrowRight,
  ClipboardPaste,
  Copy,
  ExternalLink,
  Globe,
  Link,
  type LucideIcon,
  Power,
  Scissors,
  Settings,
  TextSelect,
} from "lucide-react";
import { Fragment, useEffect, useState } from "react";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { openExternal } from "@/platform/browser_flows";
import { hasSettings, openSettings } from "./settings";

interface Item {
  icon: LucideIcon;
  keys?: string;
  name: string;
  run: () => unknown;
}

interface OpenMenu {
  groups: Item[][];
  /** Counts the openings, so the next one starts at its own place. */
  id: number;
  x: number;
  y: number;
}

type Field = HTMLInputElement | HTMLTextAreaElement;

const NOT_TEXT = new Set([
  "button",
  "checkbox",
  "color",
  "file",
  "radio",
  "range",
  "submit",
]);
const isMac = navigator.userAgent.includes("Mac");
const keys = (key: string) => (isMac ? `\u2318${key}` : `Ctrl+${key}`);

function fieldAt(target: Element): Field | null {
  const field = target.closest<Field>("input, textarea");
  return field && !field.disabled && !NOT_TEXT.has(field.type) ? field : null;
}

function fieldItems(field: Field): Item[] {
  const hasSelection = field.selectionStart !== field.selectionEnd;
  // What is typed in a password field can't be copied, as in any app.
  const canCopy = hasSelection && field.type !== "password";
  const inField = (run: () => unknown) => () => {
    field.focus();
    return run();
  };
  const items: Item[] = [];
  if (canCopy && !field.readOnly) {
    items.push({
      name: "cut",
      icon: Scissors,
      keys: keys("X"),
      run: inField(() => document.execCommand("cut")),
    });
  }
  if (canCopy) {
    items.push({
      name: "copy",
      icon: Copy,
      keys: keys("C"),
      run: inField(() => document.execCommand("copy")),
    });
  }
  if (!field.readOnly) {
    items.push({
      name: "paste",
      icon: ClipboardPaste,
      keys: keys("V"),
      run: async () => {
        // Nothing to paste: the clipboard is empty, or holds a picture.
        const text = await readText().catch(() => "");
        field.focus();
        document.execCommand("insertText", false, text);
      },
    });
  }
  if (field.value) {
    items.push({
      name: "selectAll",
      icon: TextSelect,
      keys: keys("A"),
      run: inField(() => field.select()),
    });
  }
  return items;
}

function contentItems(target: Element): Item[] {
  const items: Item[] = [];
  const link = target.closest("a");
  if (link?.href && link.origin !== window.location.origin) {
    const { href } = link;
    items.push(
      {
        name: "openLink",
        icon: ExternalLink,
        run: () => openExternal(href),
      },
      {
        name: "copyLink",
        icon: Link,
        run: () => navigator.clipboard.writeText(href),
      }
    );
  }
  const text = window.getSelection()?.toString();
  if (text) {
    items.push({
      name: "copy",
      icon: Copy,
      keys: keys("C"),
      run: () => navigator.clipboard.writeText(text),
    });
  }
  return items;
}

function appItems(): Item[] {
  const items: Item[] = [
    { name: "back", icon: ArrowLeft, run: () => window.history.back() },
    { name: "forward", icon: ArrowRight, run: () => window.history.forward() },
  ];
  if (hasSettings()) {
    items.push({
      name: "settings",
      icon: Settings,
      keys: keys(","),
      run: openSettings,
    });
  }
  items.push({
    name: "openSite",
    icon: Globe,
    run: () => openExternal(session.instance),
  });
  // Closing the window only hides it, and some desktops on Linux show no tray.
  if (isTauri()) {
    items.push({ name: "quit", icon: Power, run: () => invoke("quit") });
  }
  return items;
}

function groupsAt(target: Element): Item[][] {
  const field = fieldAt(target);
  const own = field ? fieldItems(field) : contentItems(target);
  // In a field or on a selection, the menu is about the text.
  return own.length > 0 ? [own] : [appItems().slice(0, 2), appItems().slice(2)];
}

const RELOAD_KEYS = new Set(["F5", "BrowserRefresh"]);

/** A reload throws the open screen away. An app has no such key. */
function stopReload(event: KeyboardEvent): void {
  const isReload =
    RELOAD_KEYS.has(event.key) ||
    ((event.ctrlKey || event.metaKey) && event.code === "KeyR");
  if (isReload) {
    event.preventDefault();
  }
}

/** Takes the place of the web view's own menu, with its Reload and Inspect. */
export function ContextMenu() {
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  const [isOpen, setIsOpen] = useState(false);

  useEffect(() => {
    const onContextMenu = (event: MouseEvent) => {
      event.preventDefault();
      const { target, clientX: x, clientY: y } = event;
      if (target instanceof Element && !target.closest("[role=menu]")) {
        const groups = groupsAt(target);
        setMenu((last) => ({ groups, id: (last?.id ?? 0) + 1, x, y }));
        setIsOpen(true);
      }
    };
    document.addEventListener("contextmenu", onContextMenu);
    if (isTauri()) {
      window.addEventListener("keydown", stopReload, { capture: true });
    }
    return () => {
      document.removeEventListener("contextmenu", onContextMenu);
      window.removeEventListener("keydown", stopReload, { capture: true });
    };
  }, []);

  if (!menu) {
    return null;
  }
  const { groups, id, x, y } = menu;
  const anchor = { getBoundingClientRect: () => new DOMRect(x, y, 0, 0) };
  const isRtl = document.documentElement.dir === "rtl";

  return (
    <Menu.Root key={id} modal={false} onOpenChange={setIsOpen} open={isOpen}>
      <Menu.Portal>
        <Menu.Positioner
          align="start"
          anchor={anchor}
          className="z-110"
          side="bottom"
          sideOffset={2}
        >
          <Menu.Popup
            className="glass-thick min-w-52 rounded-xl p-1 text-card-foreground shadow-elevation-2 outline-none"
            finalFocus={false}
          >
            {groups.map((items, index) => (
              <Fragment key={items[0].name}>
                {index > 0 ? (
                  <Menu.Separator className="mx-2 my-1 h-px bg-border" />
                ) : null}
                {items.map(({ icon: Icon, keys: shortcut, name, run }) => (
                  <Menu.Item
                    className="flex h-9 cursor-default select-none items-center gap-2.5 rounded-lg px-3 text-sm outline-none data-highlighted:bg-accent"
                    key={name}
                    onClick={() => run()}
                  >
                    <Icon
                      aria-hidden="true"
                      className={`size-4 shrink-0 text-muted-foreground ${
                        isRtl && (name === "back" || name === "forward")
                          ? "-scale-x-100"
                          : ""
                      }`}
                    />
                    {translate(session.locale, `app.menu.${name}`)}
                    {shortcut ? (
                      <span
                        className="ms-auto ps-6 text-muted-foreground text-xs"
                        dir="ltr"
                      >
                        {shortcut}
                      </span>
                    ) : null}
                  </Menu.Item>
                ))}
              </Fragment>
            ))}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
