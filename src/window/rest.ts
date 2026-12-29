import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/**
 * Closed to the tray, the app keeps its connection and nothing moves: the web
 * view of Linux doesn't know that its window is hidden, and would go on drawing
 * the character. The screens already stand still for reduced motion.
 */
export function restWhileHidden(): void {
  if (!isTauri()) {
    return;
  }
  const { dataset } = document.documentElement;
  let chosen: string | undefined;
  listen<boolean>("window:shown", ({ payload: isShown }) => {
    if (!isShown) {
      chosen = dataset.motion;
      dataset.motion = "reduced";
    } else if (chosen) {
      dataset.motion = chosen;
      chosen = undefined;
    }
  });
}
