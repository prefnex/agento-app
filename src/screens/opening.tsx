import { usePage } from "@inertiajs/react";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import PageHeader from "~/components/common/page_header";
import AppLayout from "~/layouts/app";
import AppFullBleedLayout from "~/layouts/app_full_bleed";

/** The areas the rail has a name for. */
const TITLES = new Set([
  "connections",
  "feed",
  "memory",
  "spaces",
  "tasks",
  "vault",
]);
const CARDS = ["first", "second", "third", "fourth"];

function Block({ className }: { className: string }) {
  return (
    <div
      className={`rounded-2xl bg-muted/70 motion-safe:animate-pulse ${className}`}
    />
  );
}

/** The outline of a page nobody has opened yet, for the moment it is read. */
export function Opening() {
  const area = String(usePage().props.area);
  const title = TITLES.has(area) ? area : null;
  return (
    <div aria-busy="true" className="flex flex-col gap-6">
      {title ? (
        <PageHeader title={translate(session.locale, `common.nav.${title}`)} />
      ) : (
        <Block className="h-10 w-48" />
      )}
      <div className="fade-in grid animate-in gap-4 fill-mode-both delay-150 md:grid-cols-2">
        {CARDS.map((card) => (
          <Block className="h-32" key={card} />
        ))}
      </div>
    </div>
  );
}
Opening.layout = [AppLayout];

export function OpeningChat() {
  return (
    <div
      aria-busy="true"
      className="fade-in mx-auto flex w-full max-w-3xl flex-1 animate-in flex-col justify-end gap-4 fill-mode-both p-6 delay-150"
    >
      <Block className="h-11 w-1/3 self-end" />
      <Block className="h-20 w-2/3" />
      <Block className="h-11 w-1/4 self-end" />
      <Block className="h-14 w-full rounded-pill" />
    </div>
  );
}
OpeningChat.layout = [AppFullBleedLayout];
