import { tokenStore } from "@/platform/token_store";

const INSTANCE_KEY = "agento.instance";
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
  instance = localStorage.getItem(INSTANCE_KEY) ?? "";
  locale: Locale = initialLocale();
  token: string | null = null;
  /** The page asked for before sign-in, opened after it. */
  returnTo: string | null = null;
  /** A password was accepted and the second step is waiting. */
  challenge: string | null = null;

  async load(): Promise<void> {
    this.token = this.instance ? await tokenStore.read(this.instance) : null;
  }

  connect(instance: string): void {
    this.instance = instance;
    localStorage.setItem(INSTANCE_KEY, instance);
  }

  async disconnect(): Promise<void> {
    await this.signOut();
    this.instance = "";
    localStorage.removeItem(INSTANCE_KEY);
  }

  async signIn(token: string): Promise<void> {
    this.token = token;
    this.challenge = null;
    await tokenStore.write(this.instance, token);
  }

  async signOut(): Promise<void> {
    this.token = null;
    this.challenge = null;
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
