import { session } from "./session";

/** A page as it was last seen, without the props every page shares. */
export interface RememberedPage {
  component: string;
  props: Record<string, unknown>;
  url: string;
}

interface Entry extends RememberedPage {
  locale: string;
  token: string | null;
}

const MOST_PAGES = 40;

/**
 * Pages that must not open from memory:
 * - the schedule fills a form once, when it opens, so it needs today's values;
 * - an error is worth trying again;
 * - the placeholder is nobody's data.
 */
const NOT_KEPT = /^(schedule\/|errors\/|auth\/|account\/|app\/)/;
/** A file being prepared belongs to that one visit. */
const NOT_KEPT_ADDRESS = /[?&](downloadAll|beforeId)=/;

const pages = new Map<string, Entry>();

export function remember({ component, props, url }: RememberedPage): void {
  if (
    !session.token ||
    NOT_KEPT.test(component) ||
    NOT_KEPT_ADDRESS.test(url)
  ) {
    return;
  }
  // Last in, last out: the pages opened long ago go first.
  pages.delete(url);
  pages.set(url, {
    component,
    props,
    url,
    locale: session.locale,
    token: session.token,
  });
  const [oldest] = pages.keys();
  if (pages.size > MOST_PAGES) {
    pages.delete(oldest);
  }
}

/** Only for the same person, in the same language. */
export function recall(url: string): RememberedPage | null {
  const entry = pages.get(url);
  return entry?.token === session.token && entry.locale === session.locale
    ? entry
    : null;
}

export function forget(url: string): void {
  pages.delete(url);
}

export function forgetAll(): void {
  pages.clear();
}
