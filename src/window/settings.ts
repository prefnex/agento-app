/** The screens that have the rail have the settings, behind this shortcut. */
export const hasSettings = () =>
  document.querySelector("[data-slot=rail]") !== null;

export function openSettings(): void {
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: ",", ctrlKey: true })
  );
}
