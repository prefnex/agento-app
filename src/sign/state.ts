import type { Schema } from "@/gateway/contract";
import type { Locale } from "@/gateway/session";

/**
 * `touched`: the user's hand is on the mouse, and they are asked what they want.
 * `yours`: they kept it. `step`: the assistant waits for something only they may do.
 */
export type SignKind =
  | "approval"
  | "ended"
  | "running"
  | "step"
  | "touched"
  | "yours";

/** The steps it takes one after another, and which one is now. */
export type StepGroup = NonNullable<Schema<"DeviceCommand">["group"]>;

/** What the assistant does right now, and why, in its own words. */
export interface SignActivity {
  /** Missing for a step by itself. */
  group?: StepGroup;
  note?: string;
  type: Schema<"DeviceCommand">["action"]["type"] | "thinking";
}

/** A message that came to the chat meanwhile. */
export interface SignMessage {
  isFromUser: boolean;
  text: string;
}

/** What the island and the pointer show. The app's window reads it. */
export interface SignState {
  activity: SignActivity;
  assistant: Schema<"Assistant"> | null;
  /** By this device's clock. */
  endsAt: number;
  goal: string;
  /** The server could not be told what the user pressed. */
  isOffline: boolean;
  kind: SignKind;
  locale: Locale;
  message: SignMessage | null;
  /** What it does here: uses the screen, or files and commands. */
  session: Schema<"ScreenControlSession">["kind"];
}

export type SignButton = "chat" | "control" | "pause" | "resume" | "stop";

export const SIGN_ASK = "sign:ask";
export const SIGN_STATE = "sign:state";
/** From the native side: `top` or `bottom`. */
export const SIGN_EDGE = "sign:edge";
/** From the native side: how far across and down the pointer goes, or `null` once it is there. */
export const SIGN_WAY = "sign:way";
/** From the native side: a button, the shortcut (`stop`), or the user's hand. */
export const SIGN_HAPPENED = "sign:happened";
