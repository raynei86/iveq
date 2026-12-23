import { useEffect, useState } from "react";
import type { ChunkNode, PauseReason, ProjectOverview } from "../bindings";
import { call } from "../ipc/client";
import { count, money, useLive } from "../lib/state";
import { Problem, useAction } from "./basics";
import { behind, WholeBook } from "./Ahead";
import { EMPTY_SCOPE } from "./StartPanel";

const PAUSED: Record<PauseReason, string> = {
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
  waiting_for_off_peak: "Waiting for cheaper hours.",
  storage: "iveq could not save to your disk. Free some space, then continue.",
};

function Countdown({ until }: { until: string }) {
  const left = () => Math.max(0, Math.round((Date.parse(until) - Date.now()) / 1000));
  const [s, setS] = useState(left);
  useEffect(() => { const t = setInterval(() => setS(left()), 1000); return () => clearInterval(t); });
  return <>The service is busy. Trying again in {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}</>;
}

/** In the Editor view nothing is redone by itself, so it says which parts and how. */
interface Editor { chunks: ChunkNode[]; retry: (ids: string[]) => void; retrying: number }
interface Props { book: ProjectOverview; started: boolean; openQuestions: () => void; openSeries: () => void; setup: () => void; editor?: Editor }

export function StatusBar({ book: b, started, openQuestions, openSeries, setup, editor }: Props) {
  const { job, retryAt, reading } = useLive();
  const act = useAction();
  const [limit, setLimit] = useState("");
  const resume = () => act.run(() => call("job_resume", {}));
  const chunks = editor?.chunks ?? b.chapters.flatMap((c) => c.chunks);
  const done = chunks.filter((k) => k.status !== "pending" && k.status !== "translating").length;
  const spent = b.spentMicros > 0 && <small>{money(b.spentMicros)} so far (estimated)</small>;

  if (editor && editor.retrying > 0) {
    return (
      <section className="status" aria-label="Progress">
        <p role="status">Translating {count(editor.retrying, "part")} again…</p>
        <button onClick={() => void call("chunk_retry_stop", {})}>Stop</button>
      </section>
    );
  }
  if (job) {
    return (
      <section className="status" aria-label="Progress">
        {reading ? <progress max={reading.total} value={reading.done} /> : <progress max={Math.max(chunks.length, 1)} value={done} />}
        <p role="status">{retryAt ? <Countdown until={retryAt} /> : reading ? `Reading the earlier volumes, ${Math.floor((100 * reading.done) / Math.max(reading.total, 1))}% done` : b.translateThrough === null ? `Translating, ${Math.floor((100 * done) / Math.max(chunks.length, 1))}% done` : "Translating the next chapters"} {spent}</p>
        <button disabled={act.busy} onClick={() => void act.run(() => call("job_pause", { id: job.id }))}>{act.busy ? "Pausing…" : "Pause"}</button>
      </section>
    );
  }
  if (!started && !b.resumableJob) return null;
  const go = <button className="main" disabled={act.busy} onClick={() => void resume()}>Continue</button>;
  // Waiting for the reader is not a problem to solve, so real ones come first.
  const ahead = b.resumableJob?.state === "paused" && b.resumableJob.pauseReason === "read_ahead";
  const paused = ahead ? null : b.resumableJob;
  const failed = chunks.filter((k) => k.status === "qa_failed_deterministic").map((k) => k.id);
  const old = chunks.filter((k) => k.stale).map((k) => k.id);
  let text: string;
  let actions = go;
  if (paused) {
    const why = paused.pauseReason;
    text = paused.state === "interrupted" || !why ? "The last run stopped unexpectedly. Everything finished so far is saved." : PAUSED[why];
    const names = why === "questions_after_chapter_one" || why === "term_review_after_chapter_one";
    if (why === "series_review" && b.pendingLore > 0) {
      actions = <><button className="main" onClick={openSeries}>Check the names</button><button disabled={act.busy} onClick={() => void resume()}>Continue without checking</button></>;
    } else if (names && editor && b.pendingLore > 0) {
      actions = <><button className="main" onClick={openQuestions}>Review {count(b.pendingLore, "term")}</button><button disabled={act.busy} onClick={() => void resume()}>Continue without reviewing</button></>;
    } else if (names && !editor && b.openQuestions > 0) {
      actions = <><button className="main" onClick={openQuestions}>Answer {count(b.openQuestions, "question")}</button><button disabled={act.busy} onClick={() => void resume()}>Continue without answering</button></>;
    } else if (why === "key_problem" || why === "repeated_failures" || why === "no_credit") {
      actions = <><button onClick={setup}>{why === "key_problem" ? "Check the key" : "Change service or model"}</button><button className="main" disabled={act.busy} onClick={() => void resume()}>Try again</button></>;
    } else if (why === "spending_limit") {
      const raise = () => act.run(() => call("job_start", { kind: "translate", scope: { ...EMPTY_SCOPE, spendingLimitMicros: Number(limit) > 0 ? Math.round(Number(limit) * 1e6) : null } }));
      actions = <form className="row" onSubmit={(e) => { e.preventDefault(); void raise(); }}>
        <label>New limit in dollars <input type="number" min="0.01" step="0.01" value={limit} onChange={(e) => setLimit(e.target.value)} placeholder="No limit" /></label>
        <button className="main" disabled={act.busy}>Continue</button></form>;
    } else if (why === "user" && b.wholeBook) {
      actions = <>{go}<WholeBook book={b} whole={false} /></>;
    }
  } else if (editor && (done === chunks.length || (ahead && failed.length + old.length > 0))) {
    const approved = chunks.filter((k) => k.status === "approved").length;
    if (failed.length === 0 && old.length === 0) {
      return <section className="status done"><p>{approved === chunks.length ? "Every part is approved." : `${approved.toLocaleString("en")} of ${count(chunks.length, "part")} approved.`} {spent}</p></section>;
    }
    text = [failed.length > 0 && `${count(failed.length, "part")} could not be translated.`, old.length > 0 && `The glossary changed after ${count(old.length, "part was", "parts were")} translated.`].filter(Boolean).join(" ");
    const ids = [...new Set([...failed, ...old])];
    actions = <button className="main" onClick={() => editor.retry(ids)}>Translate {ids.length === 1 ? "it" : `these ${ids.length}`} again</button>;
  } else if (b.failedChunks > 0 && !editor) {
    text = `${count(b.failedChunks, "part")} of the book could not be translated.`;
    actions = <><button onClick={setup}>Try another model</button><button className="main" disabled={act.busy} onClick={() => void resume()}>Try again</button></>;
  } else if (b.staleChunks > 0 && !editor) {
    text = `Your answers affect ${count(b.staleChunks, "part")} that ${b.staleChunks === 1 ? "is" : "are"} already translated.`;
    actions = <button className="main" disabled={act.busy} onClick={() => void resume()}>Update the text</button>;
  } else if (ahead && !behind(b)) {
    text = PAUSED.read_ahead;
    actions = <WholeBook book={b} whole />;
  } else if (done < chunks.length) {
    text = "Some of this book is not translated yet.";
  } else {
    return <section className="status done"><p>Finished. {spent}</p></section>;
  }
  return (
    <section className="status" aria-label="Progress">
      <p role="status">{text} {spent}</p>
      <div className="row">{actions}</div>
      <Problem>{act.error}</Problem>
    </section>
  );
}
