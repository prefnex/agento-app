import { type FormEvent, type ReactNode, useState } from "react";
import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { Button } from "~/components/ui/button";
import { Field, FieldError, FieldLabel } from "~/components/ui/field";
import { Input } from "~/components/ui/input";
import { AddressError, checkInstance, readAddress } from "./instance_address";
import { Mark } from "./mark";

const t = (key: string, values?: Record<string, string>) =>
  translate(session.locale, `app.connect.${key}`, values);

/** The site's sign-in card, for the screens that come before it. */
function Shell({ children }: { children: ReactNode }) {
  return (
    <div className="flex min-h-dvh flex-col items-center justify-center px-4 py-10">
      <div className="flex w-full max-w-sm flex-col items-center gap-6">
        <div className="flex items-center gap-2">
          <Mark size={28} />
          <span className="font-semibold text-xl">Agento</span>
        </div>
        <main className="glass-thick w-full rounded-2xl p-8 text-card-foreground shadow-elevation-3">
          {children}
        </main>
      </div>
    </div>
  );
}

/** The first screen: which Agento server to use. */
export function ConnectScreen({ onConnected }: { onConnected: () => void }) {
  const [address, setAddress] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [isBusy, setIsBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setProblem(null);
    setIsBusy(true);
    try {
      const instance = readAddress(address);
      await checkInstance(instance);
      session.connect(instance);
      onConnected();
    } catch (error) {
      setProblem(
        t(error instanceof AddressError ? error.problem : "notAgento")
      );
      setIsBusy(false);
    }
  };

  return (
    <Shell>
      <div className="flex flex-col gap-2">
        <h1 className="font-semibold text-2xl">{t("title")}</h1>
        <p className="text-muted-foreground text-sm">{t("subtitle")}</p>
      </div>
      <form className="mt-6 flex flex-col gap-4" noValidate onSubmit={submit}>
        <Field>
          <FieldLabel htmlFor="instance">{t("address")}</FieldLabel>
          <Input
            aria-describedby={problem ? "instance-error" : undefined}
            aria-invalid={problem ? "true" : "false"}
            autoComplete="url"
            autoFocus
            dir="ltr"
            id="instance"
            inputMode="url"
            onChange={(event) => setAddress(event.target.value)}
            placeholder="https://agento.example.com"
            value={address}
          />
          {problem ? (
            <FieldError id="instance-error">{problem}</FieldError>
          ) : null}
        </Field>
        <Button
          aria-busy={isBusy}
          disabled={isBusy || !address.trim()}
          type="submit"
        >
          {isBusy ? t("connecting") : t("submit")}
        </Button>
      </form>
    </Shell>
  );
}

/** The server did not answer when the app opened. */
export function UnreachableScreen({
  onChange,
  onRetry,
}: {
  onChange: () => void;
  onRetry: () => void;
}) {
  return (
    <Shell>
      <div className="flex flex-col gap-2 text-center">
        <h1 className="font-semibold text-2xl">
          {t("unreachable", { host: new URL(session.instance).host })}
        </h1>
        <p className="text-muted-foreground text-sm">{t("unreachableHint")}</p>
      </div>
      <div className="mt-6 flex flex-col gap-2">
        <Button onClick={onRetry} type="button">
          {t("retry")}
        </Button>
        <Button onClick={onChange} type="button" variant="ghost">
          {t("change")}
        </Button>
      </div>
    </Shell>
  );
}

/** In the corner of the sign-in screens: which server this is, and a way to another. */
export function ServerNote({ onChange }: { onChange: () => void }) {
  return (
    <div className="glass-regular fixed end-4 top-4 z-40 flex max-w-60 items-center gap-2 rounded-pill px-4 py-1.5 text-muted-foreground text-xs">
      <span className="truncate" dir="ltr">
        {new URL(session.instance).host}
      </span>
      <button
        className="shrink-0 text-brand underline-offset-4 hover:underline"
        onClick={onChange}
        type="button"
      >
        {t("change")}
      </button>
    </div>
  );
}
