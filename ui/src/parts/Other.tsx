import { call } from "../ipc/client";
import { tr } from "../lib/i18n";
import { type useRun, useTitle } from "../lib/state";
import { Problem, useAction } from "./basics";

/** Says that another book is being translated, and lets it be paused. */
export function Other({ run }: { run: NonNullable<ReturnType<typeof useRun>["other"]> }) {
  const act = useAction();
  const title = useTitle(run.id);
  return (
    <section className="status" aria-label={tr("Progress")}>
      <p role="status">{tr("iveq is translating “{title}”. It translates one book at a time.", { title: title ?? "…" })}</p>
      <button disabled={act.busy} onClick={() => void act.run(() => call("job_pause", { id: run.job.id }))}>{act.busy ? tr("Pausing…") : tr("Pause that book")}</button>
      <Problem>{act.error}</Problem>
    </section>
  );
}
