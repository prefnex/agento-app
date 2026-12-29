import { apiUrl } from "@/gateway/api";
import type { Instance } from "@/gateway/shared";

export type AddressProblem = "insecure" | "invalid" | "notAgento";

export class AddressError extends Error {
  readonly problem: AddressProblem;

  constructor(problem: AddressProblem) {
    super(problem);
    this.problem = problem;
  }
}

const THIS_DEVICE = new Set(["localhost", "127.0.0.1", "[::1]"]);
const HAS_SCHEME = /^[a-z][a-z\d+.-]*:\/\//i;

/** `agento.example.com/chats` becomes `https://agento.example.com`. */
export function readAddress(text: string): string {
  const typed = text.trim();
  let url: URL;
  try {
    url = new URL(HAS_SCHEME.test(typed) ? typed : `https://${typed}`);
  } catch {
    throw new AddressError("invalid");
  }
  if (
    !((url.protocol === "https:" || url.protocol === "http:") && url.hostname)
  ) {
    throw new AddressError("invalid");
  }
  // The token is sent on every request, so only this device may go without TLS.
  if (url.protocol === "http:" && !THIS_DEVICE.has(url.hostname)) {
    throw new AddressError("insecure");
  }
  return url.origin;
}

/** Makes sure an Agento server that speaks this API is there. */
export async function checkInstance(address: string): Promise<void> {
  let about: { data?: Instance };
  try {
    const response = await fetch(apiUrl("/instance", address), {
      headers: { Accept: "application/json" },
      credentials: "omit",
    });
    about = await response.json();
  } catch {
    throw new AddressError("notAgento");
  }
  if (about.data?.apiVersion !== "v1") {
    throw new AddressError("notAgento");
  }
}
