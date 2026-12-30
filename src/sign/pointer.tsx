import { translate } from "@/gateway/messages";
import type { SignState } from "./state";

/** The assistant's own pointer, with its name on it. It stays where it stopped. */
export function Pointer({ state }: { state: SignState }) {
  const { assistant, kind, locale } = state;
  if (kind !== "running" && kind !== "touched") {
    return null;
  }
  const isBlocked = kind === "touched";
  return (
    <div
      className="sign-pointer flex items-start"
      data-blocked={isBlocked}
      dir="ltr"
    >
      <svg
        aria-hidden="true"
        className="shrink-0 fill-brand stroke-white drop-shadow-md"
        height="44"
        strokeLinejoin="round"
        strokeWidth="1.5"
        viewBox="0 0 24 24"
        width="44"
      >
        <path d="M3 2l15 9-7 1.6L7.5 19z" />
      </svg>
      <span
        className="mt-8 -ml-3 max-w-52 truncate rounded-pill bg-primary px-3 py-1 font-medium text-primary-foreground text-xs shadow-elevation-1"
        dir="auto"
      >
        {isBlocked
          ? translate(locale, "app.sign.blocked")
          : (assistant?.name ?? "Agento")}
      </span>
    </div>
  );
}
