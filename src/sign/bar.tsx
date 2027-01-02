import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { MessageCircle, Pause, Square } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { translate } from "@/gateway/messages";
import { Button } from "~/components/ui/button";
import { Face } from "./face";
import {
  SIGN_EDGE,
  type SignButton,
  type SignKind,
  type SignState,
  type StepGroup,
} from "./state";
import { Progress, Steps } from "./steps";

const SHORTCUT = "Ctrl + Alt + X";
const SOON_SECONDS = 60;
/** The window's room around the island, for its shadow. */
const ROOM = 12;
/** A mouse that only passes over it doesn't make it grow. */
const BEFORE_GROWING_MS = 220;

/** What reads differently when it works with files and leaves the mouse alone. */
const WORK_TEXTS = new Set([
  "running",
  "runningHint",
  "approvalHint",
  "ended",
  "endedHint",
]);

type Text = (key: string, values?: Record<string, string | number>) => string;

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
      className={`shrink-0 text-xs tabular-nums ${
        seconds < SOON_SECONDS ? "text-warning" : "text-muted-foreground"
      }`}
      dir="ltr"
      title={label}
    >
      {time}
    </span>
  );
}

function useEdge(): string {
  const [edge, setEdge] = useState("top");
  useEffect(() => {
    const listening = listen<string>(SIGN_EDGE, ({ payload }) =>
      setEdge(payload)
    );
    return () => {
      listening.then((stop) => stop());
    };
  }, []);
  return edge;
}

/** The size of what is inside, so the island can grow to it, and take clicks there only. */
function useIsland(edge: string) {
  const content = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ height: 48, width: 280 });
  useLayoutEffect(() => {
    const inside = content.current;
    if (!inside) {
      return;
    }
    const observer = new ResizeObserver(() =>
      setSize({ height: inside.offsetHeight, width: inside.offsetWidth })
    );
    observer.observe(inside);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    invoke("sign_covers", {
      island: {
        ...size,
        x: (window.innerWidth - size.width) / 2,
        y: edge === "top" ? ROOM : window.innerHeight - ROOM - size.height,
      },
    });
  }, [edge, size]);
  return { content, size };
}

function Buttons({ kind, text }: { kind: SignKind; text: Text }) {
  return (
    <div className="flex flex-wrap items-center gap-1.5">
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
      {kind === "touched" || kind === "yours" ? null : (
        <Button onClick={() => press("chat")} size="sm" variant="secondary">
          {text("openChat")}
        </Button>
      )}
    </div>
  );
}

type NameOf = (step: StepGroup["steps"][number]) => string;

/** What it does now, and what comes after it. */
function Doing({
  isOpen,
  nameOf,
  state,
  text,
}: {
  isOpen: boolean;
  nameOf: NameOf;
  state: SignState;
  text: Text;
}) {
  const { activity, kind } = state;
  const isRunning = kind === "running";
  const isThinking = isRunning && activity.type === "thinking";
  const type = activity.type === "thinking" ? null : activity.type;
  const { group, note } = activity;
  const next = group?.steps[group.index + 1];
  const title =
    isRunning && !isThinking && note ? note : text(`activity.${activity.type}`);
  let under: string | undefined;
  if (isThinking) {
    under = note;
  } else if (group) {
    under = next ? text("next", { step: nameOf(next) }) : text("lastStep");
  } else if (note && type) {
    under = text(`activity.${type}`);
  }
  return (
    <div className="flex min-w-0 flex-1 flex-col" role="status">
      <bdi
        className={`font-semibold text-base leading-snug ${isOpen ? "line-clamp-2" : "truncate"} ${isThinking ? "sign-thinking" : ""}`}
      >
        {isRunning ? title : text(kind)}
      </bdi>
      {isRunning && under ? (
        <bdi
          className="sign-note truncate text-muted-foreground text-xs"
          key={under}
        >
          {under}
        </bdi>
      ) : null}
    </div>
  );
}

function Message({ from, text }: { from: string; text: string }) {
  return (
    <p className="sign-note flex items-start gap-2 rounded-2xl bg-secondary px-3 py-2 text-xs">
      <MessageCircle aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
      <bdi className="line-clamp-2">
        <span className="font-semibold">
          {from}
          {": "}
        </span>
        {text}
      </bdi>
    </p>
  );
}

function More({
  nameOf,
  state,
  text,
}: {
  nameOf: NameOf;
  state: SignState;
  text: Text;
}) {
  const { activity, goal, isOffline, kind } = state;
  const isRunning = kind === "running" && !isOffline;
  const hint = kind === "running" ? <bdi>{goal}</bdi> : text(`${kind}Hint`);
  return (
    <div className="sign-note flex flex-col gap-2 px-2 pb-1">
      {isRunning && activity.group ? (
        <Steps group={activity.group} nameOf={nameOf} />
      ) : null}
      <p
        className={`line-clamp-2 text-xs ${isOffline ? "text-destructive" : "text-muted-foreground"}`}
      >
        {isOffline ? text("offline") : hint}
      </p>
      {isRunning ? (
        <p className="text-muted-foreground text-xs">{text("runningHint")}</p>
      ) : null}
      <Buttons kind={kind} text={text} />
    </div>
  );
}

/**
 * Says that the assistant has the mouse, what it does with it and why, and lets
 * the user take it (SCN-12, SCN-13). Small while it works, and it grows when
 * there is something to read or to decide, or under the user's mouse.
 */
export function Bar({ state }: { state: SignState }) {
  const {
    activity,
    assistant,
    endsAt,
    isOffline,
    kind,
    locale,
    message,
    session,
  } = state;
  const [isUnderMouse, setIsUnderMouse] = useState(false);
  const growing = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(growing.current), []);
  const edge = useEdge();
  const { content, size } = useIsland(edge);
  const name = assistant?.name ?? "Agento";
  const text: Text = (key, values) => {
    const own = session === "work" && WORK_TEXTS.has(key) ? "work." : "";
    return translate(locale, `app.sign.${own}${key}`, {
      name,
      shortcut: SHORTCUT,
      ...values,
    });
  };
  const nameOf: NameOf = ({ note, type }) => note ?? text(`activity.${type}`);
  const group = kind === "running" ? activity.group : undefined;

  const isOpen = kind !== "running" || isOffline || isUnderMouse;
  const width =
    isOpen || message || group ? "w-[460px]" : "w-max min-w-80 max-w-[460px]";
  return (
    // biome-ignore lint/a11y/noNoninteractiveElementInteractions: only shows more; every control is a button
    <section
      aria-label={text("running")}
      className="sign-island"
      data-edge={edge}
      data-scheme="dark"
      onMouseEnter={() => {
        growing.current = setTimeout(
          () => setIsUnderMouse(true),
          BEFORE_GROWING_MS
        );
      }}
      onMouseLeave={() => {
        clearTimeout(growing.current);
        setIsUnderMouse(false);
      }}
      style={{ height: size.height, width: size.width }}
    >
      <Face isNear={isUnderMouse} name={name} state={state} />
      <div className="sign-inside">
        <div
          className={`flex flex-col gap-2.5 p-2.5 text-foreground ${width}`}
          ref={content}
        >
          <div className="flex min-h-12 items-center gap-3 ps-[76px]">
            <Doing isOpen={isOpen} nameOf={nameOf} state={state} text={text} />
            {kind === "ended" ? null : (
              <>
                <TimeLeft endsAt={endsAt} label={text("timeLeft")} />
                <Button
                  aria-label={text("stop")}
                  className="size-11 shrink-0 rounded-full"
                  onClick={() => press("stop")}
                  size="icon"
                  title={`${text("stop")} (${SHORTCUT})`}
                  variant="destructive"
                >
                  <Square aria-hidden="true" className="fill-current" />
                </Button>
              </>
            )}
          </div>
          {group ? (
            <Progress
              group={group}
              label={text("progress", {
                step: group.index + 1,
                total: group.steps.length,
              })}
            />
          ) : null}
          {message ? (
            <Message
              from={message.isFromUser ? text("you") : name}
              key={message.text}
              text={message.text}
            />
          ) : null}
          {isOpen ? <More nameOf={nameOf} state={state} text={text} /> : null}
        </div>
      </div>
    </section>
  );
}
