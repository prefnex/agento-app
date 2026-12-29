import { resolveTheme } from "#theme/resolve_theme";
import { applyTheme, guestMode } from "@/platform/theme";
import { request } from "./api";
import type { Answer } from "./contract";
import { loadMessages, messagesFor } from "./messages";
import { oneTime } from "./one_time";
import { session } from "./session";

export type Me = Answer<"/me">;
export type Instance = Answer<"/instance">;
type Settings = Answer<"/settings">;

const FRESH_FOR_MS = 30_000;

/** Keeps the last answer, so a page that polls doesn't ask for everything again. */
class Cached<T> {
  private value: T | null = null;
  private readAt = 0;
  private reading: Promise<T> | null = null;
  private readonly read: () => Promise<T>;

  constructor(read: () => Promise<T>) {
    this.read = read;
  }

  expire(): void {
    this.readAt = 0;
    this.reading = null;
  }

  get(): Promise<T> {
    if (this.value !== null && Date.now() - this.readAt < FRESH_FOR_MS) {
      return Promise.resolve(this.value);
    }
    if (!this.reading) {
      const reading = this.read().then(
        (value) => {
          // An answer asked for before the last change is not kept.
          if (this.reading === reading) {
            this.value = value;
            this.readAt = Date.now();
            this.reading = null;
          }
          return value;
        },
        (error) => {
          if (this.reading === reading) {
            this.reading = null;
          }
          throw error;
        }
      );
      this.reading = reading;
    }
    return this.reading;
  }
}

export const me = new Cached<Me>(() => request("GET", "/me"));
export const instance = new Cached<Instance>(() => request("GET", "/instance"));
const settings = new Cached<Settings>(() => request("GET", "/settings"));

/** Something changed, here or elsewhere: the next page reads everything again. */
export function expireShared(): void {
  me.expire();
  settings.expire();
}

export function expireSettings(): void {
  settings.expire();
}

function themeProps(theme: Instance["theme"], mode: string) {
  const resolved = resolveTheme(
    mode,
    theme as Parameters<typeof resolveTheme>[1]
  );
  applyTheme(resolved);
  const { theme: values } = resolved;
  return {
    mode: values.mode,
    scheme: values.scheme,
    accent: values.accent,
    preset: values.preset,
    glass: values.glass,
    motion: values.motion,
    radius: values.radius,
    density: values.density,
    spacingDensity: values.spacingDensity,
    font: values.font,
    appFont: values.appFont,
  };
}

async function common(namespaces: string[]) {
  await loadMessages(session.locale);
  return {
    errors: {},
    locale: session.locale,
    direction: session.locale === "ar" ? "rtl" : "ltr",
    messages: messagesFor(session.locale, ["common", ...namespaces]),
    can: { manageInstance: false },
  };
}

async function guestProps() {
  const { name, theme } = await instance.get();
  return {
    ...(await common([])),
    productName: name,
    preferences: themeProps(theme, guestMode()),
  };
}

/** An account that must finish something first has no settings to show yet. */
function settingsOrNothing(): Promise<Settings | null> {
  return settings.get().catch(() => null);
}

async function memberProps() {
  const [mine, sections, about] = await Promise.all([
    me.get(),
    settingsOrNothing(),
    instance.get(),
  ]);
  session.setLocale(mine.user.locale);
  return {
    ...(await common(["settings", "auth"])),
    productName: about.name,
    preferences: themeProps(mine.theme, mine.theme.mode),
    user: mine.user,
    assistantSummary: mine.assistant,
    ideasCount: mine.ideasCount,
    settingsData: sections
      ? {
          ...sections,
          security: { ...sections.security, ...oneTime.security() },
          channels: { ...sections.channels, ...oneTime.channels() },
          system: null,
        }
      : undefined,
  };
}

/** The props every page of the site has (its Inertia middleware). */
export function sharedProps(): Promise<Record<string, unknown>> {
  return session.token ? memberProps() : guestProps();
}
