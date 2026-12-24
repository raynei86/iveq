import { joined, tr } from "../lib/i18n";
import { useEffect } from "react";
import type { ChapterNode, ProjectOverview } from "../bindings";
import { call } from "../ipc/client";
import { client, money, useEstimate, useRun } from "../lib/state";
import { Problem, useAction } from "./basics";
import { EMPTY_SCOPE, highest } from "./StartPanel";

const pending = (c: ChapterNode) => c.chunks.some((k) => k.status === "pending");

/** Tells the app which chapter is open, so translation keeps ahead of it. */
export function useReading(chapter: string | null | undefined, started: boolean) {
  useEffect(() => {
    if (!chapter || !started) return;
    // If going on fails, the status bar offers to continue and then says why.
    void call("reading_at", { chapterId: chapter, jump: false })
      .then((further) => { if (further) void client.invalidateQueries({ queryKey: ["book"] }); }, () => undefined);
  }, [chapter, started]);
}

/** Chapters that should be ready by now but are not. */
export const behind = (b: ProjectOverview) => b.chapters.some((c) => (b.translateThrough === null || c.ordinal <= b.translateThrough) && pending(c));

export const isFar = (b: ProjectOverview, c: ChapterNode | undefined) => !!c && b.translateThrough !== null && c.ordinal > b.translateThrough && c.chunks.length > 0 && c.chunks.every((k) => k.status === "pending");

/** Shown in place of a chapter well past the translated ones. */
export function FarAhead({ book: b, chapter }: { book: ProjectOverview; chapter: ChapterNode }) {
  const estimate = useEstimate(b.id);
  const act = useAction();
  const { other } = useRun(b.id);
  const n = b.chapters.filter((c) => c.ordinal <= chapter.ordinal && pending(c)).length;
  const cost = (estimate.data?.perChapterMicros ?? 0) * n;
  const go = () => act.run(async () => {
    await call("reading_at", { chapterId: chapter.id, jump: true });
    await client.invalidateQueries({ queryKey: ["book"] });
  });
  return (
    <section className="start">
      <p>{joined([tr("This chapter has not been translated yet."), tr("iveq works in order and stays two chapters ahead of you, so names and story stay consistent.")])}</p>
      <Problem>{act.error}</Problem>
      <button disabled={act.busy || !!other} onClick={() => void go()}>{n === 1 ? tr("Translate this chapter") : tr("Translate the {n} chapter up to here|Translate the {n} chapters up to here", { n })}</button>
      {cost > 0 && <p className="hint">{tr("About {cost}, and two more chapters after that.", { cost: money(cost) })}</p>}
    </section>
  );
}

/** Changes whether a run waits for cheaper hours. A run keeps the choice it started
 *  with, so it stops for a moment. */
export async function setWaiting(b: ProjectOverview, job: string, wait: boolean) {
  await call("job_pause", { id: job });
  await call("job_start", { kind: "translate", scope: { ...EMPTY_SCOPE, spendingLimitMicros: b.spendingLimitMicros, waitForOffPeak: wait } });
  await client.invalidateQueries({ queryKey: ["book"] });
}

/** Changes how much is translated, and goes on. */
export function WholeBook({ book: b, whole }: { book: ProjectOverview; whole: boolean }) {
  const estimate = useEstimate(b.id);
  const act = useAction();
  const go = () => act.run(async () => {
    await call("job_start", { kind: "translate", scope: { ...EMPTY_SCOPE, spendingLimitMicros: b.spendingLimitMicros, wholeBook: whole } });
    await client.invalidateQueries({ queryKey: ["book"] });
  });
  const e = estimate.data;
  return <>
    {whole && !!e?.highMicros && <small>{tr("The rest costs about {low} to {high}.", { low: money(e.lowMicros), high: money(highest(e, b.waitForOffPeak)) })}</small>}
    <button disabled={act.busy} onClick={() => void go()}>{whole ? tr("Translate the whole book") : tr("Only stay ahead of me")}</button>
    <Problem>{act.error}</Problem>
  </>;
}
