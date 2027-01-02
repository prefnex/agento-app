import { listen } from "@tauri-apps/api/event";
import { type CSSProperties, useEffect, useState } from "react";
import { translate } from "@/gateway/messages";
import { SIGN_WAY, type SignState } from "./state";

type Look = "click" | "drag" | "idle" | "move" | "stopped" | "type" | "wait";

/** What it shows at the place itself, once it is there. */
const AT_WORK = {
  click: "click",
  drag: "drag",
  open_app: "wait",
  type: "type",
  wait: "wait",
} as const satisfies Partial<Record<string, Look>>;

/** The trail is drawn towards the lower right, and goes behind the way. */
const DRAWN_AT = 45;
const behind = ([across, down]: [number, number]) =>
  (Math.atan2(-down, -across) * 180) / Math.PI - DRAWN_AT;

type Progress = "before" | "moving" | "there";

/** Which way it goes, and how far it is with this step. */
function useWay(step: string) {
  const [way, setWay] = useState<{ angle: number; at: Progress }>({
    angle: 0,
    at: "before",
  });
  const [lastStep, setLastStep] = useState(step);
  if (step !== lastStep) {
    setLastStep(step);
    setWay(({ angle }) => ({ angle, at: "before" }));
  }
  useEffect(() => {
    const listening = listen<[number, number] | null>(SIGN_WAY, ({ payload }) =>
      setWay(({ angle }) => ({
        angle: payload ? behind(payload) : angle,
        at: payload ? "moving" : "there",
      }))
    );
    return () => {
      listening.then((stop) => stop());
    };
  }, []);
  return way;
}

export function lookOf(
  { activity, kind }: Pick<SignState, "activity" | "kind">,
  at: Progress
): Look {
  if (kind !== "running") {
    return "stopped";
  }
  const look = AT_WORK[activity.type as keyof typeof AT_WORK] ?? "idle";
  if (at === "moving") {
    return look === "drag" ? look : "move";
  }
  // This page hears of a click before the mouse goes there: nothing is pressed on the way.
  const isEarly = at === "before" && (look === "click" || look === "drag");
  return isEarly ? "idle" : look;
}

/**
 * The assistant's own pointer (T306 DC-44): light trails behind the way it goes,
 * and what it does there has a shape. It stays where it stopped.
 */
export function Pointer({ state }: { state: SignState }) {
  const { activity, assistant, kind, locale } = state;
  const { angle, at } = useWay(
    `${activity.type} ${activity.group?.index} ${activity.note}`
  );
  if (kind !== "running" && kind !== "touched") {
    return null;
  }
  const look = lookOf(state, at);
  let label = assistant?.name ?? "Agento";
  if (look === "stopped") {
    label = translate(locale, "app.sign.blocked");
  } else if (look !== "idle") {
    label = translate(locale, `app.sign.activity.${activity.type}`);
  }
  return (
    <div
      className="sign-pointer"
      data-look={look}
      dir="ltr"
      style={{ "--angle": `${angle}deg` } as CSSProperties}
    >
      <span className="sign-ring" />
      <span className="sign-line" />
      <svg aria-hidden="true" className="sign-arrow" viewBox="0 0 50 50">
        <defs>
          <linearGradient
            gradientUnits="userSpaceOnUse"
            id="sign-trail"
            x1="16"
            x2="54"
            y1="16"
            y2="54"
          >
            <stop offset="0" stopColor="var(--brand-dark)" />
            <stop offset="1" stopColor="var(--brand-dark)" stopOpacity="0" />
          </linearGradient>
        </defs>
        <g className="sign-way">
          <path
            className="sign-trail"
            d="M19.5 9.5Q43 33 57 57Q33 43 9.5 19.5Q8.5 8.5 19.500 9.5Z"
            fill="url(#sign-trail)"
          />
        </g>
        <path
          d="M3.6 6.8C2.9 4.8 4.8 2.9 6.8 3.6L37 14.4C39.6 15.3 39.5 19 36.9 19.8L25.2 23.4C24.3 23.7 23.7 24.3 23.4 25.2L19.800 36.9C19 39.5 15.3 39.6 14.4 37Z"
          fill="#fff"
          stroke="#14213d"
          strokeLinejoin="round"
          strokeWidth="2.2"
          transform="translate(4 4) scale(.8) translate(-4 -4)"
        />
      </svg>
      <span className="sign-spin" />
      <svg aria-hidden="true" className="sign-caret" viewBox="0 0 14 32">
        {["#14213d", "#fff"].map((color, index) => (
          <path
            d="M2 2c3 0 5 1 5 3.5V26.5C7 29 5 30 2 30M12 2C9 2 7 3 7 5.5M12 30c-3 0-5-1-5-3.5"
            fill="none"
            key={color}
            stroke={color}
            strokeLinecap="round"
            strokeWidth={index ? 2.4 : 5}
          />
        ))}
      </svg>
      <span className="sign-name" dir="auto">
        {label}
      </span>
    </div>
  );
}
