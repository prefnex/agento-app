import { translate } from "@/gateway/messages";
import { session } from "@/gateway/session";
import { Button } from "~/components/ui/button";
import { Mark } from "./mark";

export type ServerProblem = "unreachable" | "unsupported";

const t = (key: string, values?: Record<string, string>) =>
  translate(session.locale, `app.connect.${key}`, values);

/** The app opened, and its server did not answer or has no API for it. */
export function ProblemScreen({ problem }: { problem: ServerProblem }) {
  return (
    <div className="flex min-h-dvh flex-col items-center justify-center px-4 py-10">
      <div className="flex w-full max-w-sm flex-col items-center gap-6">
        <div className="flex items-center gap-2">
          <Mark size={28} />
          <span className="font-semibold text-xl">Agento</span>
        </div>
        <main className="glass-thick w-full rounded-2xl p-8 text-card-foreground shadow-elevation-3">
          <div className="flex flex-col gap-2 text-center">
            <h1 className="font-semibold text-2xl">
              {t(problem, { host: new URL(session.instance).host })}
            </h1>
            <p className="text-muted-foreground text-sm">
              {t(`${problem}Hint`)}
            </p>
          </div>
          <Button
            className="mt-6 w-full"
            onClick={() => window.location.reload()}
            type="button"
          >
            {t("retry")}
          </Button>
        </main>
      </div>
    </div>
  );
}
