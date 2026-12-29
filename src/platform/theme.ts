import type { ResolveThemeResult } from "#theme/resolve_theme";

const MODE_KEY = "agento.mode";
const LAST_KEY = "agento.theme";

const root = document.documentElement;
let applied = "";

function schemeOf(mode: string): "light" | "dark" {
  if (mode === "system") {
    return window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  }
  return mode === "dark" ? "dark" : "light";
}

function paint({
  attributes,
  style,
}: Pick<ResolveThemeResult, "attributes" | "style">): void {
  for (const [name, value] of Object.entries(attributes)) {
    root.setAttribute(name, value);
  }
  root.setAttribute("style", style);
  root.dataset.scheme = schemeOf(attributes["data-mode"]);
}

/**
 * Puts a theme on `<html>`, as the site's server does. Only a theme that
 * changed: Settings previews a choice there before it is saved.
 */
export function applyTheme({ attributes, style }: ResolveThemeResult): void {
  const theme = JSON.stringify({ attributes, style });
  if (theme === applied) {
    return;
  }
  applied = theme;
  localStorage.setItem(LAST_KEY, theme);
  paint({ attributes, style });
}

/** The colors of the last run, before anything is read from the server. */
export function applyLastTheme(): void {
  const last = localStorage.getItem(LAST_KEY);
  if (last) {
    paint(JSON.parse(last));
    return;
  }
  root.dataset.mode = guestMode();
  root.dataset.scheme = schemeOf(guestMode());
}

/** The mode a signed-out person picked. The site keeps it in a cookie. */
export function guestMode(): string {
  return localStorage.getItem(MODE_KEY) ?? "system";
}

/** The mode switcher writes the choice on `<html>`; keep it for the next run. */
export function rememberGuestMode(isGuest: () => boolean): void {
  new MutationObserver(() => {
    if (isGuest() && root.dataset.mode) {
      localStorage.setItem(MODE_KEY, root.dataset.mode);
    }
  }).observe(root, { attributeFilter: ["data-mode"] });

  window
    .matchMedia("(prefers-color-scheme: dark)")
    .addEventListener("change", () => {
      if (root.dataset.mode === "system") {
        root.dataset.scheme = schemeOf("system");
      }
    });
}
