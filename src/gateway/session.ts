import { setEnabledHere } from "@/platform/screen_control";
import { tokenStore } from "@/platform/token_store";

const LOCALE_KEY = "agento.locale";

export type Locale = "ar" | "en";

function initialLocale(): Locale {
  const saved = localStorage.getItem(LOCALE_KEY);
  if (saved === "ar" || saved === "en") {
    return saved;
  }
  return navigator.language.startsWith("ar") ? "ar" : "en";
}

/** Where the app is connected, and as whom. */
class Session {
  /** The server, fixed when the app is built (`VITE_SERVER_URL`). */
  readonly instance: string = import.meta.env.VITE_SERVER_URL;
  locale: Locale = initialLocale();
  token: string | null = null;
  /** The page asked for before sign-in, opened after it. */
  returnTo: string | null = null;
  /** A password was accepted and the second step is waiting. */
  challenge: string | null = null;

  async load(): Promise<void> {
    this.token = await tokenStore.read(this.instance);
  }

  async signIn(token: string): Promise<void> {
    this.token = token;
    this.challenge = null;
    await tokenStore.write(this.instance, token);
  }

  async signOut(): Promise<void> {
    this.token = null;
    this.challenge = null;
    // The next sign-in is a new device to the server, and may be another person.
    await setEnabledHere(false).catch(() => undefined);
    await setEnabledHere(false, "work").catch(() => undefined);
    await tokenStore.remove(this.instance);
  }

  setLocale(locale: Locale): void {
    this.locale = locale;
    localStorage.setItem(LOCALE_KEY, locale);
  }

  takeReturnTo(): string {
    const target = this.returnTo ?? "/chats";
    this.returnTo = null;
    return target;
  }
}

export const session = new Session();
