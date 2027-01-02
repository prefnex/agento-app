import { expect, test } from "vitest";
import { moodOf } from "@/sign/face";
import { lookOf } from "@/sign/pointer";
import type { SignActivity, SignKind } from "@/sign/state";

const state = (type: SignActivity["type"], kind: SignKind = "running") => ({
  activity: { type },
  isOffline: false,
  kind,
});

test("the pointer presses only where it arrived, and not while the user has the mouse", () => {
  const click = state("click");
  expect(
    (["before", "moving", "there"] as const).map((at) => lookOf(click, at))
  ).toEqual(["idle", "move", "click"]);
  expect(lookOf(state("type"), "before")).toBe("type");
  expect(lookOf(state("click", "touched"), "there")).toBe("stopped");
});

test("the face shows what happens", () => {
  expect(moodOf(state("thinking"))).toBe("think");
  expect(moodOf(state("screenshot"))).toBe("read");
  expect(moodOf(state("type"))).toBe("act");
  expect(moodOf(state("type", "approval"))).toBe("ask");
  expect(moodOf({ ...state("type"), isOffline: true })).toBe("stuck");
});
