import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AppWindow,
  Bot,
  Brain,
  Clock,
  Eye,
  FileSearch,
  FileText,
  FolderOpen,
  Hand,
  Hourglass,
  Image,
  Keyboard,
  Lightbulb,
  type LucideIcon,
  MessageCircle,
  MousePointer2,
  MousePointerClick,
  Move,
  MoveVertical,
  Pause,
  PencilLine,
  Plug,
  Square,
  Terminal,
  ZoomIn,
} from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { translate } from "@/gateway/messages";
import AssistantAvatar from "~/components/assistant/assistant_avatar";
import { Button } from "~/components/ui/button";
import {
  SIGN_EDGE,
  type SignActivity,
  type SignButton,
  type SignKind,
  type SignState,
} from "./state";

const SHORTCUT = "Ctrl + Alt + X";
const SOON_SECONDS = 60;
/** The window's room around the island, for its shadow. */
const ROOM = 12;

/** What reads differently when it works with files and leaves the mouse alone. */
const WORK_TEXTS = new Set([
  "running",
  "runningHint",
  "approvalHint",
  "ended",
  "endedHint",
]);

type Text = (key: string) => string;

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

const STATUS = {
  approval: "paused",
  ended: "idle",
  running: "working",
  step: "paused",
  touched: "paused",
  yours: "paused",
} as const satisfies Record<SignKind, string>;

const ICONS: Record<SignActivity["type"], LucideIcon> = {
  check_process: Hourglass,
  click: MousePointerClick,
  drag: Move,
  edit_file: PencilLine,
  list_files: FolderOpen,
  look_around: FolderOpen,
  look_at_image: Image,
  mcp_call: Plug,
  mcp_tools: Plug,
  move: MousePointer2,
  open_app: AppWindow,
  open_program: AppWindow,
  press: Keyboard,
  read_file: FileText,
  read_skill: Lightbulb,
  remember: Lightbulb,
  run: Terminal,
  screenshot: Eye,
  scroll: MoveVertical,
  search_files: FileSearch,
  start_worker: Bot,
  stop_process: Square,
  thinking: Brain,
  type: Keyboard,
  wait: Clock,
  write_file: PencilLine,
  zoom: ZoomIn,
};

const LOOKING = new Set<SignActivity["type"]>([
  "screenshot",
  "zoom",
  "look_around",
  "list_files",
  "search_files",
  "read_file",
  "read_skill",
  "check_process",
  "look_at_image",
]);

/** How the assistant's face takes what is going on: `sign.css` moves it. */
function moodOf({ activity, kind }: SignState): string {
  if (kind !== "running") {
    return kind;
  }
  if (activity.type === "thinking" || activity.type === "wait") {
    return "thinking";
  }
  return LOOKING.has(activity.type) ? "looking" : "acting";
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

/** The assistant's face, and a small sign of what it does. */
function Face({ isOpen, state }: { isOpen: boolean; state: SignState }) {
  const { activity, assistant, kind } = state;
  const isRunning = kind === "running";
  const Icon = isRunning ? ICONS[activity.type] : Hand;
  return (
    <span className="sign-face relative shrink-0" data-mood={moodOf(state)}>
      {assistant ? (
        <AssistantAvatar
          preset={assistant.avatarPreset}
          size={isOpen ? 44 : 34}
          status={STATUS[kind]}
        />
      ) : null}
      <span
        className="sign-reaction absolute -end-1 -bottom-1 grid size-4.5 place-items-center rounded-full bg-primary text-primary-foreground"
        key={isRunning ? activity.type : kind}
      >
        <Icon aria-hidden="true" className="size-3" />
      </span>
    </span>
  );
}

function Doing({
  isOpen,
  state,
  text,
}: {
  isOpen: boolean;
  state: SignState;
  text: Text;
}) {
  const { activity, kind } = state;
  const isRunning = kind === "running";
  const isThinking = isRunning && activity.type === "thinking";
  return (
    <div className="flex min-w-0 flex-1 flex-col" role="status">
      <span
        className={`font-semibold text-sm ${isOpen ? "line-clamp-2" : "truncate"} ${isThinking ? "sign-thinking" : ""}`}
      >
        {text(isRunning ? `activity.${activity.type}` : kind)}
      </span>
      {isRunning && activity.note ? (
        <bdi
          className={`sign-note text-muted-foreground text-xs ${isOpen ? "line-clamp-2" : "truncate"}`}
          key={activity.note}
        >
          {activity.note}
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

function More({ state, text }: { state: SignState; text: Text }) {
  const { goal, isOffline, kind } = state;
  const hint = kind === "running" ? <bdi>{goal}</bdi> : text(`${kind}Hint`);
  return (
    <div className="sign-note flex flex-col gap-2 px-1 pb-1">
      <p
        className={`line-clamp-2 text-xs ${isOffline ? "text-destructive" : "text-muted-foreground"}`}
      >
        {isOffline ? text("offline") : hint}
      </p>
      {kind === "running" && !isOffline ? (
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
  const { assistant, endsAt, isOffline, kind, locale, message, session } =
    state;
  const [isUnderMouse, setIsUnderMouse] = useState(false);
  const edge = useEdge();
  const { content, size } = useIsland(edge);
  const name = assistant?.name ?? "Agento";
  const text: Text = (key) => {
    const own = session === "work" && WORK_TEXTS.has(key) ? "work." : "";
    return translate(locale, `app.sign.${own}${key}`, {
      name,
      shortcut: SHORTCUT,
    });
  };

  const isOpen = kind !== "running" || isOffline || isUnderMouse;
  const width = isOpen || message ? "w-[440px]" : "w-max max-w-[440px]";
  return (
    // biome-ignore lint/a11y/noNoninteractiveElementInteractions: only shows more; every control is a button
    <section
      aria-label={text("running")}
      className="sign-island"
      data-edge={edge}
      data-scheme="dark"
      onMouseEnter={() => setIsUnderMouse(true)}
      onMouseLeave={() => setIsUnderMouse(false)}
      style={{ height: size.height, width: size.width }}
    >
      <div
        className={`flex flex-col gap-2.5 p-2 text-foreground ${width}`}
        ref={content}
      >
        <div className="flex items-center gap-2.5">
          <Face isOpen={isOpen} state={state} />
          <Doing isOpen={isOpen} state={state} text={text} />
          {kind === "ended" ? null : (
            <>
              <TimeLeft endsAt={endsAt} label={text("timeLeft")} />
              <Button
                aria-label={text("stop")}
                className="size-9 shrink-0"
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
        {message ? (
          <Message
            from={message.isFromUser ? text("you") : name}
            key={message.text}
            text={message.text}
          />
        ) : null}
        {isOpen ? <More state={state} text={text} /> : null}
      </div>
    </section>
  );
}
