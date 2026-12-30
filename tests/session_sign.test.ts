import { expect, test, vi } from "vitest";
import type { LiveEvent } from "@/live/stream";
import type { SignState } from "@/sign/state";

const native: string[] = [];
const asked: string[] = [];
let sign: SignState | undefined;
let happen: (what: { payload: string }) => void = () => undefined;
let news: (event: LiveEvent) => void = () => undefined;
let isOnline = true;
const server = {
  id: "s",
  status: "running",
  goal: "Write a note",
  startedAt: "2026-12-30T10:00:00Z",
  expiresAt: "2026-12-30T10:15:00Z",
};

vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => true,
  invoke: (name: string) => {
    native.push(name);
    return Promise.resolve();
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  emitTo: (_: string, __: string, state: SignState) => {
    sign = state;
  },
  listen: (name: string, given: typeof happen) => {
    if (name === "sign:happened") {
      happen = given;
    }
    return Promise.resolve();
  },
}));
vi.mock("@/live/stream", () => ({
  liveStream: {
    listen: (given: typeof news) => {
      news = given;
    },
  },
}));
vi.mock("@/gateway/session", () => ({ session: { token: "t", locale: "en" } }));
vi.mock("@/gateway/shared", () => ({ me: { last: { assistant: null } } }));
vi.mock("@/gateway/api", () => ({
  ApiError: class extends Error {},
  request: (_: string, path: string) => {
    if (!isOnline) {
      return Promise.reject(new Error("offline"));
    }
    asked.push(path.split("/").at(-1) ?? "");
    return Promise.resolve({ session: { ...server } });
  },
}));

const { followSession, startSessionSign } = await import(
  "@/screen_control/session"
);
startSessionSign();
const press = (payload: string) => happen({ payload });
const settled = () => followSession();

test("a touch asks the user, and only their answer gives the mouse back", async () => {
  await followSession();
  expect(sign?.kind).toBe("running");

  press("touched");
  await settled();
  // The server's word is older than the hand.
  expect(sign?.kind).toBe("touched");
  expect(asked).toContain("pause");
  expect(native).not.toContain("give_mouse_back");

  press("control");
  await settled();
  expect(sign?.kind).toBe("yours");

  isOnline = false;
  press("resume");
  await settled();
  expect(sign).toMatchObject({ isOffline: true, kind: "yours" });
  expect(native).not.toContain("give_mouse_back");

  isOnline = true;
  press("resume");
  await settled();
  expect(native).toContain("give_mouse_back");
  expect(sign).toMatchObject({ isOffline: false, kind: "running" });
});

test("a stop without a network ends it here, and it doesn't come back", async () => {
  vi.useFakeTimers();
  isOnline = false;
  press("stop");
  await vi.advanceTimersByTimeAsync(10);
  expect(sign?.kind).toBe("ended");
  expect(native).toContain("end_screen_control");

  // Back online, the server is told, and still says that it runs.
  isOnline = true;
  asked.length = 0;
  native.length = 0;
  news({ type: "account.changed", area: "screen_control" });
  await vi.advanceTimersByTimeAsync(4000);
  expect(asked).toContain("stop");
  expect(native).not.toContain("show_screen_control");
  vi.useRealTimers();
});
