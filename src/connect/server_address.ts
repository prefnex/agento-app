/** Read by `vite.config.ts` too, so it imports nothing. */
const THIS_DEVICE = new Set(["localhost", "127.0.0.1", "[::1]"]);

/** The origin of the server in `VITE_SERVER_URL`. A wrong one stops the build. */
export function readServerAddress(text: string | undefined): string {
  let url: URL;
  try {
    url = new URL(text?.trim() ?? "");
  } catch {
    throw new Error(
      "Set VITE_SERVER_URL in .env to the address of an Agento server, such as https://agento.example.com"
    );
  }
  // The token is sent on every request, so only this device may go without TLS.
  const isSafe =
    url.protocol === "https:" ||
    (url.protocol === "http:" && THIS_DEVICE.has(url.hostname));
  if (!isSafe) {
    throw new Error("VITE_SERVER_URL must start with https://");
  }
  return url.origin;
}
