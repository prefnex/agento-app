import { isTauri } from "@tauri-apps/api/core";
import { request } from "@/gateway/api";
import type { Schema } from "@/gateway/contract";
import { type LiveEvent, liveStream } from "@/live/stream";
import { perform } from "@/platform/screen_control";
import { sessionIsShown, showActivity } from "./session";

let last: Promise<void> = Promise.resolve();

/**
 * Takes a command, does it and answers with the picture. The server gives each
 * command once, and only while its session runs, so a repeated event finds
 * nothing. What was taken is never tried again, and the server asks for a new
 * picture when an answer is lost.
 */
async function carryOut(id: string): Promise<void> {
  try {
    await sessionIsShown();
    const command = await request<Schema<"DeviceCommand">>(
      "POST",
      `/screen-control/commands/${id}/take`
    );
    const { action, group, note } = command;
    showActivity({ group, note, type: action.type });
    const result = await perform(command);
    // Between the steps of a group there is nothing to think about.
    const isGoingOn = group && group.index < group.steps.length - 1;
    if (!(isGoingOn && result.status === "done")) {
      showActivity({ type: "thinking" });
    }
    await request("POST", `/screen-control/commands/${id}/result`, {
      body: result,
    });
  } catch {
    // Already taken, over, or no network. Nothing is written about it: the
    // error could hold what was typed.
  }
}

function onEvent({ type, commandId }: LiveEvent): void {
  if (type === "device.command" && commandId) {
    // One at a time, in the order they came.
    last = last.then(() => carryOut(commandId));
  }
}

/** Screen control on this device (P026, T306 DC-22). */
export function startDeviceCommands(): void {
  if (isTauri()) {
    liveStream.listen(onEvent);
  }
}
