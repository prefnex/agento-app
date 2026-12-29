import type { Schema } from "@/gateway/contract";
import type { Locale } from "@/gateway/session";

/** What the panel shows. The app's window reads it: the panel has no account. */
export interface TrayState {
  approvals: number;
  assistant: Schema<"Assistant"> | null;
  chats: { id: string; preview: string | null; title: string }[];
  /** `null` until the window has answered. */
  isSignedIn: boolean | null;
  locale: Locale;
}

export const ASK = "tray:ask";
export const ANSWER = "tray:state";
/** The window can answer from now on. */
export const READY = "tray:ready";
/** From the panel or the tray's menu: the screen to show in the window. */
export const GO = "tray:go";
export const SETTINGS = "settings";
