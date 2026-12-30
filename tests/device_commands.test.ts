import { beforeEach, expect, test, vi } from "vitest";
import type { LiveEvent } from "@/live/stream";

const calls: string[] = [];
let listener: (event: LiveEvent) => void = () => undefined;
const waiting = new Set<string>();

vi.mock("@tauri-apps/api/core", () => ({
  isTauri: () => true,
  invoke: (name: string, { command }: { command: { id: string } }) => {
    calls.push(`${name} ${command.id}`);
    return Promise.resolve({ status: "done" });
  },
}));
vi.mock("@/live/stream", () => ({
  liveStream: {
    listen: (given: typeof listener) => {
      listener = given;
    },
  },
}));
vi.mock("@/gateway/api", () => ({
  request: (_: string, path: string) => {
    calls.push(path);
    const [, , , id, step] = path.split("/");
    // The server gives a command once, and only one of a running session.
    if (step === "take" && !waiting.delete(id)) {
      return Promise.reject(new Error("not found"));
    }
    return Promise.resolve({ action: { type: "screenshot" }, id });
  },
}));

const { startDeviceCommands } = await import("@/screen_control/commands");

beforeEach(() => {
  calls.length = 0;
  startDeviceCommands();
});

test("each command is done once, in order, and a repeated or unknown one is not", async () => {
  waiting.add("a").add("b");
  for (const commandId of ["a", "a", "unknown", "b"]) {
    listener({ type: "device.command", commandId });
  }
  listener({ type: "account.changed" });

  await vi.waitFor(() =>
    expect(calls.at(-1)).toBe("/screen-control/commands/b/result")
  );
  expect(calls).toEqual([
    "/screen-control/commands/a/take",
    "perform_device_command a",
    "/screen-control/commands/a/result",
    "/screen-control/commands/a/take",
    "/screen-control/commands/unknown/take",
    "/screen-control/commands/b/take",
    "perform_device_command b",
    "/screen-control/commands/b/result",
  ]);
});
