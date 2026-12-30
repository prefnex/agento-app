import { expect, test, vi } from "vitest";

const system = vi.hoisted(() => ({
  shown: (_isShown: boolean): void => undefined,
  notify: vi.fn(() => Promise.resolve()),
  request: vi.fn(),
  event: (_event: { type: string }): void => undefined,
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: system.notify,
  isTauri: () => true,
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (_name: string, handler: (event: { payload: boolean }) => void) => {
    system.shown = (payload) => handler({ payload });
  },
}));
vi.mock("@/gateway/api", () => ({ request: system.request }));
vi.mock("@/gateway/shared", () => ({
  me: { last: { assistant: { name: "Nour" } } },
}));
vi.mock("@/live/stream", () => ({
  liveStream: {
    listen: (handler: typeof system.event) => {
      system.event = handler;
    },
  },
}));

import { session } from "@/gateway/session";
import { startNotifications } from "@/live/notifications";
import { plainText } from "@/live/plain_text";

const at = (minute: number) => `2026-12-30T10:0${minute}:00.000Z`;

test("a reply is a notification only while the window is closed, and only once", async () => {
  Object.defineProperty(session, "token", { value: "token" });
  const chat = { id: "c1", kind: "main", lastActivityAt: at(1) };
  const channel = { id: "c2", kind: "channel", lastActivityAt: at(1) };
  const messages = [
    { id: "m1", role: "assistant", content: "Old", createdAt: at(1) },
  ];
  system.request.mockImplementation((_method: string, path: string) =>
    Promise.resolve(
      path === "/conversations" ? [{ ...chat }, { ...channel }] : { messages }
    )
  );
  const changed = async () => {
    system.event({ type: "conversation.changed" });
    await new Promise((resolve) => setTimeout(resolve, 5));
  };
  const write = (role: string, content: string, minute: number) => {
    messages.push({ id: `m${minute}`, role, content, createdAt: at(minute) });
    chat.lastActivityAt = at(minute);
  };

  startNotifications();
  write("assistant", "On screen", 2);
  await changed();
  system.shown(false);
  await changed();
  write("user", "From my phone", 3);
  channel.lastActivityAt = at(3);
  await changed();
  expect(system.notify).not.toHaveBeenCalled();

  write("assistant", "**Done**, see [this](https://a.b)", 4);
  await changed();
  await changed();
  expect(system.notify).toHaveBeenCalledExactlyOnceWith("notify", {
    title: "Nour",
    body: "Done, see this",
    to: "/chats/c1",
  });

  system.shown(true);
  write("assistant", "Seen", 5);
  await changed();
  expect(system.notify).toHaveBeenCalledOnce();
});

test("a long reply is cut, and keeps the names it mentions", () => {
  expect(plainText("## Plan\n- run `my_file.ts`\n- 2 * 3")).toBe(
    "Plan run my_file.ts 2 * 3"
  );
  expect([...plainText("🙂".repeat(300))]).toHaveLength(201);
});
