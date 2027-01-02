import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import AssistantAvatar, {
  type AssistantMood,
} from "~/components/assistant/assistant_avatar";
import type { SignActivity, SignState } from "./state";

const LOOK_EVERY_MS = 120;
/** From here on, in the page's units, his eyes turn about half of the way. */
const FAR = 150;
/** As far as his eyes turn, on the 100 wide face. */
const TURN = { x: 7, y: 5 };

const READING = new Set<SignActivity["type"]>([
  "check_process",
  "list_files",
  "look_around",
  "look_at_image",
  "read_file",
  "read_skill",
  "screenshot",
  "search_files",
  "zoom",
]);

const WAITING = {
  approval: "ask",
  ended: "glad",
  step: "stuck",
  touched: "ask",
  yours: "calm",
} as const;

export function moodOf({
  activity,
  isOffline,
  kind,
}: Pick<SignState, "activity" | "isOffline" | "kind">): AssistantMood {
  if (isOffline) {
    return "stuck";
  }
  if (kind !== "running") {
    return WAITING[kind];
  }
  if (activity.type === "thinking" || activity.type === "wait") {
    return "think";
  }
  return READING.has(activity.type) ? "read" : "act";
}

const isStill = () =>
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Where his eyes turn to follow the mouse, the assistant's or the user's. */
function useGaze(face: React.RefObject<HTMLElement | null>) {
  const [gaze, setGaze] = useState({ x: 0, y: 0 });
  useEffect(() => {
    if (isStill()) {
      return;
    }
    const look = async () => {
      const mouse = await invoke<[number, number] | null>("mouse_from_sign");
      const at = face.current?.getBoundingClientRect();
      if (!(mouse && at)) {
        return;
      }
      const across = mouse[0] - at.left - at.width / 2;
      const down = mouse[1] - at.top - at.height / 2;
      const distance = Math.hypot(across, down) + FAR;
      // Whole steps, so a mouse that stands still draws nothing.
      const x = Math.round((across / distance) * TURN.x * 2) / 2;
      const y = Math.round((down / distance) * TURN.y * 2) / 2;
      setGaze((last) => (last.x === x && last.y === y ? last : { x, y }));
    };
    const timer = setInterval(
      () => look().catch(() => undefined),
      LOOK_EVERY_MS
    );
    return () => clearInterval(timer);
  }, [face]);
  return gaze;
}

/** The assistant as the user made them. They follow the mouse, and don't mind a poke. */
export function Face({
  isNear,
  name,
  state,
}: {
  isNear: boolean;
  name: string;
  state: SignState;
}) {
  const face = useRef<HTMLButtonElement>(null);
  const gaze = useGaze(face);
  const mood = moodOf(state);
  if (!state.assistant) {
    return null;
  }
  const poke = () => {
    if (!isStill()) {
      face.current?.firstElementChild?.animate(
        [
          { transform: "none" },
          { offset: 0.25, transform: "scale(1.14, 0.8)" },
          { offset: 0.55, transform: "scale(0.94, 1.08)" },
          { transform: "none" },
        ],
        { duration: 520, easing: "ease-out" }
      );
    }
  };
  return (
    <button
      aria-label={name}
      className="sign-face"
      data-mood={mood}
      onClick={poke}
      ref={face}
      type="button"
    >
      <span className="sign-body">
        <AssistantAvatar
          gaze={gaze}
          mood={mood === "calm" && isNear ? "glad" : mood}
          preset={state.assistant.avatarPreset}
          size={68}
        />
      </span>
    </button>
  );
}
