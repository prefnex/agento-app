import { invoke } from "@tauri-apps/api/core";
import { Pause, Square } from "lucide-react";
import { useEffect, useState } from "react";
import { translate } from "@/gateway/messages";
import AssistantAvatar from "~/components/assistant/assistant_avatar";
import { Button } from "~/components/ui/button";
import type { SignButton, SignKind, SignState } from "./state";

const SHORTCUT = "Ctrl + Alt + X";
const SOON_SECONDS = 60;

const press = (button: SignButton) => invoke("press_sign", { button });

function useSecondsLeft(endsAt: number): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return Math.max(0, Math.ceil((endsAt - now) / 1000));
}

function TimeLeft({ endsAt, label }: { endsAt: number; label: string }) {
  const seconds = useSecondsLeft(endsAt);
  const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  return (
    <span
      className={`rounded-pill px-2.5 py-1 font-medium text-xs tabular-nums ${
        seconds < SOON_SECONDS
          ? "bg-warning-soft text-warning"
          : "bg-secondary text-secondary-foreground"
      }`}
      dir="ltr"
      title={label}
    >
      {time}
    </span>
  );
}

const STATUS = {
  approval: "paused",
  ended: "idle",
  running: "working",
  step: "paused",
  touched: "paused",
  yours: "paused",
} as const satisfies Record<SignKind, string>;

/** Says that the assistant has the mouse, and lets the user take it (SCN-12, SCN-13). */
export function Bar({ state }: { state: SignState }) {
  const { assistant, endsAt, goal, isOffline, kind, locale } = state;
  const name = assistant?.name ?? "Agento";
  const text = (key: string) =>
    translate(locale, `app.sign.${key}`, { name, shortcut: SHORTCUT });

  return (
    <section
      aria-label={text("running")}
      className="sign-bar flex w-full items-center gap-3 rounded-3xl border border-border bg-card px-4 py-2.5 text-foreground shadow-elevation-2"
      key={kind === "touched" ? "touched" : "bar"}
    >
      {assistant ? (
        <AssistantAvatar
          preset={assistant.avatarPreset}
          size={44}
          status={STATUS[kind]}
        />
      ) : null}
      <div className="flex min-w-0 flex-1 flex-col" role="status">
        <span className="truncate font-semibold text-sm">{text(kind)}</span>
        {kind === "running" ? (
          <bdi className="truncate text-xs">{goal}</bdi>
        ) : null}
        <span
          className={`line-clamp-2 text-xs ${isOffline ? "text-destructive" : "text-muted-foreground"}`}
        >
          {text(isOffline ? "offline" : `${kind}Hint`)}
        </span>
      </div>
      {kind === "ended" ? null : (
        <TimeLeft endsAt={endsAt} label={text("timeLeft")} />
      )}
      <div className="flex shrink-0 items-center gap-1.5">
        {kind === "running" ? (
          <Button onClick={() => press("pause")} size="sm" variant="secondary">
            <Pause aria-hidden="true" />
            {text("pause")}
          </Button>
        ) : null}
        {kind === "touched" ? (
          <>
            <Button onClick={() => press("resume")} size="sm">
              {text("letContinue")}
            </Button>
            <Button
              onClick={() => press("control")}
              size="sm"
              variant="secondary"
            >
              {text("control")}
            </Button>
          </>
        ) : null}
        {kind === "yours" || kind === "step" ? (
          <Button onClick={() => press("resume")} size="sm">
            {text("resume")}
          </Button>
        ) : null}
        {kind === "approval" || kind === "step" || kind === "ended" ? (
          <Button onClick={() => press("chat")} size="sm" variant="secondary">
            {text("openChat")}
          </Button>
        ) : null}
        {kind === "ended" ? null : (
          <Button
            onClick={() => press("stop")}
            size="sm"
            title={SHORTCUT}
            variant="destructive"
          >
            <Square aria-hidden="true" className="fill-current" />
            {text("stop")}
          </Button>
        )}
      </div>
    </section>
  );
}
