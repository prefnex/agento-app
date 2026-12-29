import { requestFile } from "@/gateway/api";
import { createMatcher } from "@/gateway/routes";

const findPreview = createMatcher([{ pattern: "/vault/files/:id/preview" }]);

/** An `<img>` can't send the token, so the picture is read here and handed to it. */
async function show(image: HTMLImageElement): Promise<void> {
  const source = image.getAttribute("src") ?? "";
  const found = source.startsWith("/") ? findPreview(source) : null;
  if (!found) {
    return;
  }
  image.removeAttribute("src");
  try {
    const response = await requestFile(
      `/vault/files/${found.params.id}/preview`
    );
    const url = URL.createObjectURL(await response.blob());
    image.addEventListener("load", () => URL.revokeObjectURL(url), {
      once: true,
    });
    image.src = url;
  } catch {
    // The alternative text stays, as for any picture that doesn't load.
  }
}

function picturesIn(node: Node): Iterable<HTMLImageElement> {
  if (node instanceof HTMLImageElement) {
    return [node];
  }
  return node instanceof Element ? node.querySelectorAll("img") : [];
}

function onChange({ type, target, addedNodes }: MutationRecord): void {
  const changed = type === "attributes" ? [target] : addedNodes;
  for (const node of changed) {
    for (const image of picturesIn(node)) {
      show(image);
    }
  }
}

export function loadPreviews(): void {
  new MutationObserver((changes) => {
    for (const change of changes) {
      onChange(change);
    }
  }).observe(document.documentElement, {
    attributeFilter: ["src"],
    childList: true,
    subtree: true,
  });
}
