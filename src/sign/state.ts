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

/** What the bar and the pointer show. The app's window reads it. */
export interface SignState {
  assistant: Schema<"Assistant"> | null;
  /** By this device's clock. */
  endsAt: number;
  goal: string;
  /** The server could not be told what the user pressed. */
  isOffline: boolean;
  kind: SignKind;
  locale: Locale;
}

export type SignButton = "chat" | "control" | "pause" | "resume" | "stop";

export const SIGN_ASK = "sign:ask";
export const SIGN_STATE = "sign:state";
/** From the native side: a button, the shortcut (`stop`), or the user's hand. */
export const SIGN_HAPPENED = "sign:happened";
