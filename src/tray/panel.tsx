import { invoke } from "@tauri-apps/api/core";
import {
  AppWindow,
  ChevronRight,
  type LucideIcon,
  MessageCircle,
  Power,
  Settings,
  ShieldCheck,
} from "lucide-react";
import type { ReactNode } from "react";
import { Mark } from "@/connect/mark";
import { translate } from "@/gateway/messages";
import AssistantAvatar from "~/components/assistant/assistant_avatar";
import { SETTINGS, type TrayState } from "./state";

const go = (to?: string) => invoke("open_from_tray", { to });

function Row({
  children,
  icon: Icon,
  onClick,
  tone = "text-muted-foreground",
}: {
  children: ReactNode;
  icon: LucideIcon;
  onClick: () => void;
  tone?: string;
}) {
  return (
    <button
      className="group flex min-h-10 w-full items-center gap-3 rounded-lg px-3 py-1.5 text-start text-sm outline-none transition-colors hover:bg-brand-soft focus-visible:bg-brand-soft"
      onClick={onClick}
      type="button"
    >
      <Icon
        aria-hidden="true"
        className={`size-4 shrink-0 group-hover:text-brand ${tone}`}
      />
      {children}
    </button>
  );
}

const DOTS = {
  idle: "bg-success",
  paused: "bg-warning",
  working: "bg-brand motion-safe:animate-pulse",
};

/** The assistant, what waits for the user, and the last chats. */
export function TrayPanel({ state }: { state: TrayState }) {
  const { approvals, assistant, chats, isSignedIn, locale } = state;
  const text = (key: string, values?: Record<string, number | string>) =>
    translate(locale, key, values);
  const status = assistant?.status;
  const statusText =
    status?.state === "working" && status.taskTitle
      ? text("common.assistant.status.workingOn", { task: status.taskTitle })
      : text(`common.assistant.status.${status?.state ?? "idle"}`);

  return (
    <section
      aria-label="Agento"
      className="tray-panel flex w-full flex-col gap-1 rounded-2xl p-2 text-foreground shadow-elevation-2"
    >
      <button
        className="group flex items-center gap-3 rounded-xl p-2 text-start outline-none transition-colors hover:bg-brand-soft focus-visible:bg-brand-soft"
        onClick={() => go()}
        type="button"
      >
        {assistant && status ? (
          <AssistantAvatar
            preset={assistant.avatarPreset}
            size={48}
            status={status.state}
          />
        ) : (
          <span className="flex size-12 items-center justify-center text-brand">
            <Mark size={32} />
          </span>
        )}
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="truncate font-semibold">
            {assistant?.name ?? "Agento"}
          </span>
          <span className="flex items-center gap-1.5 text-muted-foreground text-xs">
            {status ? (
              <>
                <span
                  className={`size-1.5 shrink-0 rounded-full ${DOTS[status.state]}`}
                />
                <span className="truncate">{statusText}</span>
              </>
            ) : (
              isSignedIn === false && text("app.tray.signIn")
            )}
          </span>
        </span>
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground rtl:-scale-x-100"
        />
      </button>

      {approvals > 0 ? (
        <Row icon={ShieldCheck} onClick={() => go("/chats")} tone="text-brand">
          <span className="flex-1 font-medium">
            {text("app.tray.approvals")}
          </span>
          <span className="flex h-5 min-w-5 items-center justify-center rounded-pill bg-primary px-1.5 font-semibold text-primary-foreground text-xs">
            {approvals}
          </span>
        </Row>
      ) : null}

      {chats.length > 0 ? (
        <>
          <h2 className="px-3 pt-2 pb-0.5 font-medium text-muted-foreground text-xs">
            {text("conversations.chats.title")}
          </h2>
          {chats.map(({ id, preview, title }) => (
            <Row
              icon={MessageCircle}
              key={id}
              onClick={() => go(`/chats/${id}`)}
            >
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate font-medium">{title}</span>
                {preview ? (
                  <span className="truncate text-muted-foreground text-xs">
                    <bdi>{preview}</bdi>
                  </span>
                ) : null}
              </span>
            </Row>
          ))}
        </>
      ) : null}

      <hr className="mx-3 my-1 border-border" />
      <Row icon={AppWindow} onClick={() => go()}>
        {text("app.tray.open")}
      </Row>
      {assistant ? (
        <Row icon={Settings} onClick={() => go(SETTINGS)}>
          {text("app.tray.settings")}
        </Row>
      ) : null}
      <Row icon={Power} onClick={() => invoke("quit")}>
        {text("app.tray.quit")}
      </Row>
    </section>
  );
}
