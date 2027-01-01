import { IntlMessageFormat } from "intl-messageformat";
import appArabic from "@/i18n/ar.json";
import appEnglish from "@/i18n/en.json";
import type { Locale } from "./session";

type Messages = Record<string, string>;
interface Nested {
  [key: string]: string | Nested;
}

const files = import.meta.glob<Nested>("../site/lang/*/*.json", {
  import: "default",
});
const APP_MESSAGES: Record<Locale, Nested> = {
  ar: appArabic,
  en: appEnglish,
};

const loaded: Partial<Record<Locale, Messages>> = {};

function flatten(source: Nested, prefix: string, into: Messages): void {
  for (const [key, value] of Object.entries(source)) {
    const name = `${prefix}.${key}`;
    if (typeof value === "string") {
      into[name] = value;
    } else {
      flatten(value, name, into);
    }
  }
}

async function readLocale(locale: Locale): Promise<Messages> {
  const messages: Messages = {};
  await Promise.all(
    Object.entries(files).map(async ([path, load]) => {
      const [name, folder] = path.split("/").reverse();
      if (folder === locale) {
        flatten(await load(), name.replace(".json", ""), messages);
      }
    })
  );
  const { insteadOfSite, ...own } = APP_MESSAGES[locale];
  flatten(own, "app", messages);
  // Texts of the site that speak of the browser.
  for (const [name, texts] of Object.entries(insteadOfSite)) {
    flatten(texts as Nested, name, messages);
  }
  return messages;
}

/** Reads a language once. A text missing in Arabic shows in English, as on the site. */
export async function loadMessages(locale: Locale): Promise<void> {
  loaded.en ??= await readLocale("en");
  if (locale !== "en") {
    loaded[locale] ??= { ...loaded.en, ...(await readLocale(locale)) };
  }
}

export function messagesFor(locale: Locale, namespaces: string[]): Messages {
  return Object.fromEntries(
    Object.entries(loaded[locale] ?? {}).filter(([key]) =>
      namespaces.includes(key.slice(0, key.indexOf(".")))
    )
  );
}

export function translate(
  locale: Locale,
  key: string,
  values: Record<string, string | number> = {}
): string {
  const message = loaded[locale]?.[key];
  return message
    ? String(new IntlMessageFormat(message, locale).format(values))
    : key;
}
