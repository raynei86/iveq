import { type Key, joined, tr } from "../lib/i18n";
import { useEffect, useState } from "react";
import type { ChunkNode, PauseReason, ProjectOverview } from "../bindings";
import { call } from "../ipc/client";
import { busy, busyHours, clock } from "../lib/hours";
import { money, useEstimate, useLive } from "../lib/state";
import { Problem, useAction } from "./basics";
import { behind, setWaiting, WholeBook } from "./Ahead";
import { EMPTY_SCOPE } from "./StartPanel";

const PAUSED: Record<PauseReason, Key> = {
  user: "Paused. Everything finished so far is saved.",
  series_review: "The earlier volumes have been read. Check the names that were found, then continue.",
  questions_after_chapter_one: "The first chapter is ready to read. Answer the questions so names stay right, then continue.",
  term_review_after_chapter_one: "The first chapter is ready. Review the new terms, then continue.",
  read_ahead: "The next chapters are ready. iveq translates more as you read on.",
  key_problem: "Your API key was not accepted.",
  provider_unreachable: "The translation service stopped answering. Check your internet connection, or your local model, then continue.",
  no_credit: "Your account is out of credit, or it reached a spending limit you set with the service.",
  spending_limit: "Your spending limit for this book was reached.",
  repeated_failures: "The model keeps making mistakes it cannot fix. Another model may do better.",
  storage: "iveq could not save to your disk. Free some space, then continue.",
};

function Countdown({ until }: { until: string }) {
  const left = () => Math.max(0, Math.round((Date.parse(until) - Date.now()) / 1000));
  const [s, setS] = useState(left);
  useEffect(() => { const t = setInterval(() => setS(left()), 1000); return () => clearInterval(t); });
  return <>{tr("The service is busy. Trying again in {time}", { time: `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}` })}</>;
}

/** In the Editor view nothing is redone by itself, so it says which parts and how. */
interface Editor { chunks: ChunkNode[]; retry: (ids: string[]) => void; retrying: number }
interface Props { book: ProjectOverview; started: boolean; openQuestions: () => void; openSeries: () => void; setup: () => void; editor?: Editor }

export function StatusBar({ book: b, started, openQuestions, openSeries, setup, editor }: Props) {
  const { job, retryAt, reading } = useLive();
  const act = useAction();
  const estimate = useEstimate(b.id);
  const [limit, setLimit] = useState("");
  const resume = () => act.run(() => call("job_resume", {}));
  const chunks = editor?.chunks ?? b.chapters.flatMap((c) => c.chunks);
  const done = chunks.filter((k) => k.status !== "pending" && k.status !== "translating").length;
  const spent = b.spentMicros > 0 && <small>{tr("{amount} so far (estimated)", { amount: money(b.spentMicros) })}</small>;

  if (editor && editor.retrying > 0) {
    return (
      <section className="status" aria-label={tr("Progress")}>
        <p role="status">{tr("Translating {n} part again…|Translating {n} parts again…", { n: editor.retrying })}</p>
        <button onClick={() => void call("chunk_retry_stop", {})}>{tr("Stop")}</button>
      </section>
    );
  }
  if (job) {
    return (
      <section className="status" aria-label={tr("Progress")}>
        {reading ? <progress max={reading.total} value={reading.done} /> : <progress max={Math.max(chunks.length, 1)} value={done} />}
        <p role="status">{job.waitingUntil ? tr("Waiting until {time}, when DeepSeek is cheaper.", { time: clock(new Date(job.waitingUntil)) }) : retryAt ? <Countdown until={retryAt} /> : reading ? tr("Reading the earlier volumes, {n}% done", { n: Math.floor((100 * reading.done) / Math.max(reading.total, 1)) }) : b.translateThrough === null ? tr("Translating, {n}% done", { n: Math.floor((100 * done) / Math.max(chunks.length, 1)) }) : tr("Translating the next chapters")} {spent}</p>
        <div className="row">
          {job.waitingUntil ? <button disabled={act.busy} onClick={() => void act.run(() => setWaiting(b, job.id, false))}>{tr("Don't wait")}</button>
            : !b.waitForOffPeak && estimate.data?.canWait && busy() && <button disabled={act.busy} title={tr("DeepSeek charges double during working hours in China. In your time, that is {a}–{b} and {c}–{d}.", busyHours())} onClick={() => void act.run(() => setWaiting(b, job.id, true))}>{tr("Wait for cheaper hours")}</button>}
          <button disabled={act.busy} onClick={() => void act.run(() => call("job_pause", { id: job.id }))}>{act.busy ? tr("Pausing…") : tr("Pause")}</button>
        </div>
        <Problem>{act.error}</Problem>
      </section>
    );
  }
  if (!started && !b.resumableJob) return null;
  const go = <button className="main" disabled={act.busy} onClick={() => void resume()}>{tr("Continue")}</button>;
  // Waiting for the reader is not a problem to solve, so real ones come first.
  const ahead = b.resumableJob?.state === "paused" && b.resumableJob.pauseReason === "read_ahead";
  const paused = ahead ? null : b.resumableJob;
  const failed = chunks.filter((k) => k.status === "qa_failed_deterministic").map((k) => k.id);
  const old = chunks.filter((k) => k.stale).map((k) => k.id);
  let text: string;
  let actions = go;
  if (paused) {
    const why = paused.pauseReason;
    text = paused.state === "interrupted" || !why ? tr("The last run stopped unexpectedly. Everything finished so far is saved.") : tr(PAUSED[why]);
    const names = why === "questions_after_chapter_one" || why === "term_review_after_chapter_one";
    if (why === "series_review" && b.pendingLore > 0) {
      actions = <><button className="main" onClick={openSeries}>{tr("Check the names")}</button><button disabled={act.busy} onClick={() => void resume()}>{tr("Continue without checking")}</button></>;
    } else if (names && editor && b.pendingLore > 0) {
      actions = <><button className="main" onClick={openQuestions}>{tr("Review {n} term|Review {n} terms", { n: b.pendingLore })}</button><button disabled={act.busy} onClick={() => void resume()}>{tr("Continue without reviewing")}</button></>;
    } else if (names && !editor && b.openQuestions > 0) {
      actions = <><button className="main" onClick={openQuestions}>{tr("Answer {n} question|Answer {n} questions", { n: b.openQuestions })}</button><button disabled={act.busy} onClick={() => void resume()}>{tr("Continue without answering")}</button></>;
    } else if (why === "key_problem" || why === "repeated_failures" || why === "no_credit") {
      actions = <><button onClick={setup}>{why === "key_problem" ? tr("Check the key") : tr("Change service or model")}</button><button className="main" disabled={act.busy} onClick={() => void resume()}>{tr("Try again")}</button></>;
    } else if (why === "spending_limit") {
      const raise = () => act.run(() => call("job_start", { kind: "translate", scope: { ...EMPTY_SCOPE, spendingLimitMicros: Number(limit) > 0 ? Math.round(Number(limit) * 1e6) : null } }));
      actions = <form className="row" onSubmit={(e) => { e.preventDefault(); void raise(); }}>
        <label>{tr("New limit in dollars")} <input type="number" min="0.01" step="0.01" value={limit} onChange={(e) => setLimit(e.target.value)} placeholder={tr("No limit")} /></label>
        <button className="main" disabled={act.busy}>{tr("Continue")}</button></form>;
    } else if (why === "user" && b.wholeBook) {
      actions = <>{go}<WholeBook book={b} whole={false} /></>;
    }
  } else if (editor && (done === chunks.length || (ahead && failed.length + old.length > 0))) {
    const approved = chunks.filter((k) => k.status === "approved").length;
    if (failed.length === 0 && old.length === 0) {
      return <section className="status done"><p>{approved === chunks.length ? tr("Every part is approved.") : tr("{done} of {n} part approved.|{done} of {n} parts approved.", { done: approved, n: chunks.length })} {spent}</p></section>;
    }
    text = joined([
      failed.length > 0 && tr("{n} part could not be translated.|{n} parts could not be translated.", { n: failed.length }),
      old.length > 0 && tr("The glossary changed after {n} part was translated.|The glossary changed after {n} parts were translated.", { n: old.length }),
    ]);
    const ids = [...new Set([...failed, ...old])];
    actions = <button className="main" onClick={() => editor.retry(ids)}>{tr("Translate it again|Translate these {n} again", { n: ids.length })}</button>;
  } else if (b.failedChunks > 0 && !editor) {
    text = tr("{n} part of the book could not be translated.|{n} parts of the book could not be translated.", { n: b.failedChunks });
    actions = <><button onClick={setup}>{tr("Try another model")}</button><button className="main" disabled={act.busy} onClick={() => void resume()}>{tr("Try again")}</button></>;
  } else if (b.staleChunks > 0 && !editor) {
    text = tr("Your answers affect {n} part that is already translated.|Your answers affect {n} parts that are already translated.", { n: b.staleChunks });
    actions = <button className="main" disabled={act.busy} onClick={() => void resume()}>{tr("Update the text")}</button>;
  } else if (ahead && !behind(b)) {
    text = tr(PAUSED.read_ahead);
    actions = <WholeBook book={b} whole />;
  } else if (done < chunks.length) {
    text = tr("Some of this book is not translated yet.");
  } else {
    return <section className="status done"><p>{tr("Finished.")} {spent}</p></section>;
  }
  return (
    <section className="status" aria-label={tr("Progress")}>
      <p role="status">{text} {spent}</p>
      <div className="row">{actions}</div>
      <Problem>{act.error}</Problem>
    </section>
  );
}
