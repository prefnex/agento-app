import { clientHeader } from "@/platform/client_info";
import { session } from "./session";

const API_PREFIX = "/api/v1";

export type Method = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

/** One error of an answer, already in the user's language. */
export interface ApiErrorItem {
  code: string;
  field?: string;
  message: string;
  reason?: string;
  requestId?: string;
}

export interface UploadProgress {
  loaded: number;
  percentage: number;
  progress: number | undefined;
  total: number | undefined;
}

/** The server answered, and refused. */
export class ApiError extends Error {
  readonly status: number;
  readonly errors: ApiErrorItem[];

  constructor(status: number, errors: ApiErrorItem[]) {
    super(errors[0]?.message ?? `Request failed (${status})`);
    this.name = "ApiError";
    this.status = status;
    this.errors = errors;
  }

  get code(): string {
    return this.errors[0]?.code ?? "";
  }
}

/** The server did not answer at all. */
export class OfflineError extends Error {
  constructor(options?: ErrorOptions) {
    super("The server can't be reached", options);
    this.name = "OfflineError";
  }
}

export interface RequestOptions {
  body?: unknown;
  onUploadProgress?: (progress: UploadProgress) => void;
  query?: Record<string, string | null | undefined>;
  signal?: AbortSignal;
}

export function serverOrigin(): string {
  // `pnpm dev` is an origin no published server accepts, so Vite passes the
  // calls on (see vite.config.ts). A built app calls the server itself.
  return import.meta.env.MODE === "development"
    ? window.location.origin
    : session.instance;
}

export function apiUrl(path: string): string {
  return `${serverOrigin()}${API_PREFIX}${path}`;
}

export function apiHeaders(): Record<string, string> {
  return {
    Accept: "application/json",
    "Accept-Language": session.locale,
    "X-Agento-Client": clientHeader(),
    ...(session.token ? { Authorization: `Bearer ${session.token}` } : {}),
  };
}

function withQuery(path: string, query: RequestOptions["query"]): string {
  const given = Object.entries(query ?? {}).filter(
    (entry): entry is [string, string] => Boolean(entry[1])
  );
  return given.length > 0 ? `${path}?${new URLSearchParams(given)}` : path;
}

function parseAnswer(status: number, text: string): unknown {
  let body: { data?: unknown; errors?: ApiErrorItem[] } | null = null;
  try {
    body = text ? JSON.parse(text) : null;
  } catch {
    // Something between the app and the server answered instead of it.
  }
  if (status >= 200 && status < 300) {
    return body?.data;
  }
  throw new ApiError(status, body?.errors ?? []);
}

/** `fetch` can't report how much of a file was sent, so uploads go this way. */
function upload(
  url: string,
  body: FormData,
  onProgress: RequestOptions["onUploadProgress"]
): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", url);
    for (const [name, value] of Object.entries(apiHeaders())) {
      xhr.setRequestHeader(name, value);
    }
    xhr.upload.onprogress = ({ lengthComputable, loaded, total }) => {
      const progress = lengthComputable ? loaded / total : undefined;
      onProgress?.({
        loaded,
        percentage: Math.round((progress ?? 0) * 100),
        progress,
        total: lengthComputable ? total : undefined,
      });
    };
    xhr.onerror = () => reject(new OfflineError());
    xhr.onload = () => {
      try {
        resolve(parseAnswer(xhr.status, xhr.responseText));
      } catch (error) {
        reject(error);
      }
    };
    xhr.send(body);
  });
}

async function send(
  method: Method,
  url: string,
  { body, signal }: RequestOptions
): Promise<Response> {
  try {
    return await fetch(url, {
      method,
      signal,
      credentials: "omit",
      headers: {
        ...apiHeaders(),
        ...(body === undefined ? {} : { "Content-Type": "application/json" }),
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch (error) {
    if (signal?.aborted) {
      throw error;
    }
    throw new OfflineError({ cause: error });
  }
}

/** Calls the API and returns the `data` of its answer. */
export async function request<T = unknown>(
  method: Method,
  path: string,
  options: RequestOptions = {}
): Promise<T> {
  const url = apiUrl(withQuery(path, options.query));
  if (options.body instanceof FormData) {
    return (await upload(url, options.body, options.onUploadProgress)) as T;
  }
  const response = await send(method, url, options);
  return parseAnswer(response.status, await response.text()) as T;
}

/** A file's answer, unread. */
export async function requestFile(path: string): Promise<Response> {
  const response = await send("GET", apiUrl(path), {});
  if (!response.ok) {
    parseAnswer(response.status, await response.text());
  }
  return response;
}
