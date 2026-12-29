import { isTauri } from "@tauri-apps/api/core";
import { downloadDir, join } from "@tauri-apps/api/path";
import { save } from "@tauri-apps/plugin-dialog";
import { writeFile } from "@tauri-apps/plugin-fs";
import { toast } from "sonner";
import { ApiError, requestFile } from "@/gateway/api";
import { translate } from "@/gateway/messages";
import { createMatcher, fillPath } from "@/gateway/routes";
import { session } from "@/gateway/session";
import { openExternal } from "./browser_flows";

/** Links of the site that answer with a file, and their address in the API. */
const findDownload = createMatcher([
  { pattern: "/vault/files/:id/download", api: "/vault/files/{id}/download" },
  { pattern: "/vault/download-all/:token", api: "/vault/download-all/{token}" },
  {
    pattern: "/settings/privacy/export/download",
    api: "/settings/privacy/export/download",
  },
  {
    pattern: "/settings/security/vault-key/export",
    api: "/settings/security/vault-key/export",
  },
]);

const ENCODED_NAME = /filename\*=UTF-8''([^;]+)/i;
const PLAIN_NAME = /filename="?([^";]+)"?/i;

function fileNameOf(response: Response): string {
  const header = response.headers.get("Content-Disposition") ?? "";
  const encoded = ENCODED_NAME.exec(header)?.[1];
  return encoded
    ? decodeURIComponent(encoded)
    : (PLAIN_NAME.exec(header)?.[1] ?? "agento");
}

/** Asks where to keep the file, then writes it as it arrives. */
async function saveOnDevice(
  response: Response,
  name: string
): Promise<boolean> {
  const path = await save({
    defaultPath: await join(await downloadDir(), name),
  });
  if (!(path && response.body)) {
    // Not read to its end, so a file prepared once can be downloaded again.
    await response.body?.cancel();
    return false;
  }
  await writeFile(path, response.body);
  return true;
}

async function saveInBrowser(
  response: Response,
  name: string
): Promise<boolean> {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(await response.blob());
  link.download = name;
  openLink.call(link);
  URL.revokeObjectURL(link.href);
  return true;
}

async function keep(
  response: Response,
  name = fileNameOf(response)
): Promise<void> {
  const saved = await (isTauri() ? saveOnDevice : saveInBrowser)(
    response,
    name
  );
  if (saved) {
    toast.success(translate(session.locale, "app.downloadSaved"), {
      id: "download",
    });
  }
}

async function download(path: string): Promise<void> {
  try {
    await keep(await requestFile(path));
  } catch (error) {
    const message =
      error instanceof ApiError
        ? error.message
        : translate(session.locale, "app.downloadFailed");
    toast.error(message, { id: "download" });
  }
}

const openLink = HTMLAnchorElement.prototype.click;

/** The screens make a link to a text they built and click it. A web view ignores that. */
function clickLink(this: HTMLAnchorElement): void {
  if (isTauri() && this.download && this.href.startsWith("blob:")) {
    const name = this.download;
    fetch(this.href).then((response) => keep(response, name));
    return;
  }
  openLink.call(this);
}

/** Links that leave the screens: files are downloaded, other sites open in the browser. */
export function handleLinks(): void {
  HTMLAnchorElement.prototype.click = clickLink;

  document.addEventListener(
    "click",
    (event) => {
      const link =
        event.target instanceof Element ? event.target.closest("a") : null;
      if (!link?.href || link.href.startsWith("blob:")) {
        return;
      }
      const { origin, pathname, href } = new URL(link.href);
      if (
        origin !== window.location.origin ||
        link.protocol !== window.location.protocol
      ) {
        event.preventDefault();
        openExternal(href);
        return;
      }
      const found = findDownload(pathname);
      if (found) {
        event.preventDefault();
        event.stopPropagation();
        download(fillPath(found.route.api, found.params));
      }
    },
    { capture: true }
  );
}
