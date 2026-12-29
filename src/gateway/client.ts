import {
  HttpCancelledError,
  type HttpClient,
  HttpNetworkError,
  type HttpRequestConfig,
  type HttpResponse,
} from "@inertiajs/core";
import { findAction, type Outcome } from "./actions";
import { ApiError, type Method, OfflineError } from "./api";
import { forgetAll, recall, remember } from "./memory";
import { messagesFor, translate } from "./messages";
import { oneTime } from "./one_time";
import { type Flash, findPage, type Page } from "./pages";
import { session } from "./session";
import {
  expireSettings,
  expireShared,
  forgetShared,
  me,
  sharedProps,
  sharedPropsFromMemory,
} from "./shared";

/** What the site's server answers an Inertia visit with. */
export interface InertiaPage {
  component: string;
  flash: Flash;
  props: Record<string, unknown>;
  url: string;
  version: null;
}

interface PartialReload {
  component: string;
  except: string[];
  only: string[];
}

interface VisitOptions {
  errors?: Record<string, string>;
  flash?: Flash;
  partial?: PartialReload | null;
}

const MAX_REDIRECTS = 5;

/** The account states that answer every request with one page (T109 API-04). */
const STATE_PAGES: Record<string, string> = {
  ACCOUNT_CLOSED: "/account/closed",
  EMAIL_NOT_VERIFIED: "/verify-email",
  TERMS_ACCEPTANCE_REQUIRED: "/terms/accept",
  TWO_FACTOR_MANDATORY: "/settings/security",
};

/** Errors after which the step starts over from sign-in. */
const SIGN_IN_CODES = new Set([
  "REGISTRATION_CLOSED",
  "REGISTRATION_WAITLISTED",
  "ACCOUNT_SUSPENDED",
  "TWO_FACTOR_CHALLENGE_EXPIRED",
]);

/** The component on screen. Set by the app, because Inertia keeps it. */
let showing = () => "";

export function tellShowing(read: () => string): void {
  showing = read;
}

/** Changes being saved. A page read before they end would show the old data. */
const saving = new Set<Promise<unknown>>();

function currentPath(): string {
  return window.location.pathname + window.location.search;
}

async function evaluate(
  page: Page,
  partial: PartialReload | null | undefined
): Promise<Record<string, unknown>> {
  const isPartial = partial?.component === page.component;
  const isWanted = (name: string) =>
    !isPartial ||
    ((partial.only.length === 0 || partial.only.includes(name)) &&
      !partial.except.includes(name));
  const wanted = Object.entries(page.props ?? {}).filter(([name]) =>
    isWanted(name)
  );
  const values = await Promise.all(
    wanted.map(async ([name, read]) => [name, await read()] as const)
  );
  return Object.fromEntries(values);
}

async function render(
  page: Page,
  url: string,
  options: VisitOptions
): Promise<InertiaPage> {
  // Together: a page never waits for the parts around it, nor they for it.
  const [own, shared] = await Promise.all([
    evaluate(page, options.partial),
    sharedProps(),
  ]);
  return {
    component: page.component,
    version: null,
    url: page.url ?? url,
    flash: options.flash ?? {},
    props: {
      ...shared,
      ...own,
      errors: options.errors ?? {},
      pageMessages: messagesFor(session.locale, page.messages),
    },
  };
}

/** A failed read shows a page that says so, as the site does. */
async function problem(
  error: ApiError,
  url: string,
  options: VisitOptions
): Promise<InertiaPage> {
  if (error.status === 401) {
    session.returnTo ??= url;
    await session.signOut();
    forgetShared();
    forgetAll();
    return visit("/login", options);
  }
  const statePage = STATE_PAGES[error.code];
  if (statePage && statePage !== url) {
    return visit(statePage, options);
  }
  const page: Page =
    error.status >= 500 || error.status === 429
      ? {
          component: "errors/server_error",
          messages: ["errors"],
          props: { requestId: () => error.errors[0]?.requestId ?? "—" },
        }
      : {
          component:
            error.status === 403 ? "errors/forbidden" : "errors/not_found",
          messages: ["errors"],
        };
  return render(page, url, { ...options, partial: null });
}

function guard(
  access: "guest" | "any" | undefined,
  url: string
): string | null {
  if (access === "any") {
    return null;
  }
  if (access === "guest") {
    return session.token ? "/chats" : null;
  }
  if (session.token) {
    return null;
  }
  session.returnTo = url === "/" ? null : url;
  return "/login";
}

/** Builds the page of an address, following redirects. */
export async function visit(
  target: string,
  options: VisitOptions = {},
  redirects = 0
): Promise<InertiaPage> {
  const { pathname, search, searchParams } = new URL(target, "http://app");
  const url = pathname + search;
  const found = findPage(pathname);
  if (!found || redirects > MAX_REDIRECTS) {
    return problem(new ApiError(404, []), url, options);
  }
  const elsewhere = guard(found.route.for, url);
  if (elsewhere) {
    return visit(elsewhere, options, redirects + 1);
  }
  try {
    const result = await found.route.load({
      params: found.params,
      query: searchParams,
    });
    if ("to" in result) {
      const flash = { ...options.flash, ...result.flash };
      return await visit(result.to, { ...options, flash }, redirects + 1);
    }
    return await render(result, url, options);
  } catch (error) {
    if (error instanceof ApiError) {
      return problem(error, url, options);
    }
    throw error;
  }
}

/** A page whose parts are known without asking the server first. */
function pageAt(url: string): Page | null {
  const { pathname, searchParams } = new URL(url, "http://app");
  const found = findPage(pathname);
  // Some addresses start something in the browser. Those only open on a click.
  if (!found || found.route.opensBrowser || found.route.for || !session.token) {
    return null;
  }
  const page = found.route.load({
    params: found.params,
    query: searchParams,
  });
  return page instanceof Promise || "to" in page ? null : page;
}

/** Reads a page before it is asked for, so it opens at once. */
export async function prepare(url: string): Promise<void> {
  if (recall(url)) {
    return;
  }
  try {
    const page = pageAt(url);
    if (page) {
      const props = await evaluate(page, null);
      const pageMessages = messagesFor(session.locale, page.messages);
      remember({
        component: page.component,
        props: { ...props, pageMessages },
        url: page.url ?? url,
      });
    }
  } catch {
    // Opening it will say what is wrong.
  }
}

const areaOf = (component: string) => component.split("/")[0];

/**
 * What can be shown now, before the server answers: the page as it was last
 * seen, or its outline. `instant_pages.ts` then reads the page itself.
 */
function pageForNow(url: string, showing: string): InertiaPage | null {
  const shared = sharedPropsFromMemory();
  if (!shared) {
    return null;
  }
  const blank = { version: null, flash: {} };
  const known = recall(url);
  if (known) {
    return { ...blank, ...known, props: { ...known.props, ...shared } };
  }
  const page = pageAt(url);
  // Inside one area the open page is a better thing to look at than an outline.
  if (!page || areaOf(page.component) === areaOf(showing)) {
    return null;
  }
  return {
    ...blank,
    component: page.component.startsWith("chats/")
      ? "app/opening_chat"
      : "app/opening",
    url,
    props: { ...shared, area: areaOf(page.component) },
  };
}

function fieldErrors(error: ApiError): Record<string, string> {
  const errors: Record<string, string> = {};
  for (const { field, message } of error.errors) {
    if (field) {
      errors[field] ??= message;
    }
  }
  return errors;
}

/** What a refused change leaves on the page the user is still on. */
function refusal(error: ApiError): Outcome & VisitOptions {
  if (error.status === 401 || STATE_PAGES[error.code]) {
    // Reading the page again meets the same answer and lands where it should.
    return {};
  }
  const errors = fieldErrors(error);
  if (Object.keys(errors).length > 0) {
    return { errors };
  }
  return {
    flash: { error: error.message },
    to: SIGN_IN_CODES.has(error.code) ? "/login" : undefined,
  };
}

function toPlainData(data: unknown): Record<string, unknown> {
  if (data instanceof FormData) {
    return Object.fromEntries(data.entries());
  }
  return (data ?? {}) as Record<string, unknown>;
}

async function act(
  method: Method,
  path: string,
  config: HttpRequestConfig
): Promise<Outcome & VisitOptions> {
  const found = findAction(method, path);
  if (!found) {
    return { flash: { error: translate(session.locale, "app.notInApp") } };
  }
  oneTime.forget();
  const running = found.route.run({
    params: found.params,
    data: toPlainData(config.data),
    form: config.data instanceof FormData ? config.data : null,
    from: currentPath(),
    onUploadProgress: config.onUploadProgress,
  });
  saving.add(running);
  try {
    return (await running) ?? {};
  } catch (error) {
    if (error instanceof ApiError) {
      return refusal(error);
    }
    throw error;
  } finally {
    saving.delete(running);
    expireShared();
  }
}

function readPartial(
  headers: HttpRequestConfig["headers"]
): PartialReload | null {
  const read = (name: string) => String(headers?.[name] ?? "");
  const component = read("X-Inertia-Partial-Component");
  if (!component) {
    return null;
  }
  const list = (name: string) => read(name).split(",").filter(Boolean);
  return {
    component,
    only: list("X-Inertia-Partial-Data"),
    except: list("X-Inertia-Partial-Except"),
  };
}

async function answer(config: HttpRequestConfig): Promise<InertiaPage> {
  const { pathname, search } = new URL(config.url, window.location.href);
  const method = config.method.toUpperCase() as Method;
  const partial = readPartial(config.headers);
  const url = pathname + search;

  if (method === "GET") {
    // An address that is already open is being read again.
    if (!partial && url !== currentPath() && saving.size === 0) {
      const now = pageForNow(url, showing());
      if (now) {
        return now;
      }
    }
    await Promise.allSettled(saving);
    if (partial) {
      if (partial.only.includes("settingsData")) {
        expireSettings();
      }
    } else {
      me.expire();
    }
    return visit(url, { partial });
  }

  const outcome = await act(method, pathname, config);
  await Promise.allSettled(saving);
  const back = currentPath();
  const { page, success, successValues, to = back, errors, flash } = outcome;
  const make = () =>
    page
      ? render(page, back, { errors, flash })
      : visit(to, { errors, flash, partial: errors ? null : partial });
  const result = await make();
  if (success) {
    // After the page, so a language just changed is the one it is said in.
    result.flash = {
      ...result.flash,
      success: translate(session.locale, success, successValues),
    };
  }
  return result;
}

function untilAborted<T>(
  work: Promise<T>,
  { signal, url }: HttpRequestConfig
): Promise<T> {
  return new Promise((resolve, reject) => {
    const cancel = () =>
      reject(new HttpCancelledError("Request was cancelled", url));
    if (signal?.aborted) {
      cancel();
      return;
    }
    signal?.addEventListener("abort", cancel, { once: true });
    work.then(resolve, reject);
  });
}

/**
 * Stands in for the site's server: the screens keep using Inertia, and this
 * answers each of their visits from the API. A cancelled visit stops waiting,
 * but a change already on its way still reaches the server.
 */
export const gateway: HttpClient = {
  async request(config: HttpRequestConfig): Promise<HttpResponse> {
    try {
      const page = await untilAborted(answer(config), config);
      return {
        status: 200,
        data: JSON.stringify(page),
        headers: { "x-inertia": "true" },
      };
    } catch (error) {
      if (error instanceof OfflineError) {
        throw new HttpNetworkError(error.message, config.url, error);
      }
      throw error;
    }
  },
};
