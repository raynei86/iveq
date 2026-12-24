import { useState } from "react";
import type { PauseReason, ProjectCard } from "../bindings";
import { call } from "../ipc/client";
import { clock } from "../lib/hours";
import { type Key, tr } from "../lib/i18n";
import { progress } from "../lib/shelf";
import { client, useLive } from "../lib/state";
import { TARGETS } from "../lib/target";
import { LANGUAGE } from "../screens/Library";
import { Drawer, Problem, useAction } from "./basics";
import { Cover } from "./Cover";
import { Menu } from "./Menu";

/** What a paused book waits for. Reading on is enough for the rest. */
const WAITS: Partial<Record<PauseReason, Key>> = {
  user: "Paused",
  series_review: "Paused: check the names",
  questions_after_chapter_one: "Paused: has questions for you",
  term_review_after_chapter_one: "Paused: review the new terms",
  key_problem: "Paused: the API key was not accepted",
  provider_unreachable: "Paused: the service did not answer",
  no_credit: "Paused: out of credit",
  spending_limit: "Paused: spending limit reached",
  repeated_failures: "Paused: too many mistakes",
  storage: "Paused: could not save",
};

export function BookCard({ b, open, remove }: { b: ProjectCard; open: () => void; remove: () => void }) {
  const live = useLive();
  const act = useAction();
  const [renaming, setRenaming] = useState(false);
  // The list is read again only when a run starts or ends, so progress comes from the run.
  const job = b.job?.state === "running" ? (live.job?.id === b.job.id ? live.job : b.job) : null;
  const part = job && job.total ? job.done / job.total : progress(b);
  const n = Math.floor(part * 100);
  const waits = !job && b.job && (b.job.state === "interrupted" ? "Paused" : b.job.pauseReason && WAITS[b.job.pauseReason]);
  return (
    <>
      <button className="book" onClick={open}>
        <Cover book={b.id} />
        <strong>{b.title}</strong>
        <span>{tr("{from} to {to}", { from: tr(LANGUAGE[b.sourceLang]), to: tr(TARGETS[b.targetLang]) })}</span>
        <span className="meter" aria-hidden="true"><i style={{ width: `${part * 100}%` }} /></span>
        <span>{job?.waitingUntil ? tr("Waiting until {time}, {n}% done", { time: clock(new Date(job.waitingUntil)), n }) : job ? tr("Translating, {n}% done", { n }) : part === 0 ? tr("Not started") : part === 1 ? tr("Finished") : tr("{n}% translated", { n })}</span>
        {waits && part < 1 && <span className={waits === "Paused" ? undefined : "note"}>{tr(waits)}</span>}
      </button>
      <div className="under">
        {job && <button disabled={act.busy} onClick={() => void act.run(() => call("job_pause", { id: job.id }))}>{act.busy ? tr("Pausing…") : tr("Pause")}</button>}
        <span className="grow" />
        <Menu quiet label="⋯" name={tr("More for {title}", { title: b.title })} items={[
          { text: tr("Rename"), run: () => setRenaming(true) },
          { text: tr("Delete"), run: remove, disabled: !!job, why: tr("Pause the translation first") },
        ]} />
      </div>
      <Problem>{act.error}</Problem>
      {renaming && <Rename b={b} close={() => setRenaming(false)} />}
    </>
  );
}

function Rename({ b, close }: { b: ProjectCard; close: () => void }) {
  const [title, setTitle] = useState(b.title);
  const act = useAction();
  const save = () => act.run(async () => {
    await call("project_rename", { projectId: b.id, title });
    await client.invalidateQueries({ queryKey: ["books"] });
    close();
  });
  return (
    <Drawer slim title={tr("Rename")} onClose={close}>
      <form onSubmit={(e) => { e.preventDefault(); void save(); }}>
        <label>{tr("Name on the shelf")}<input data-first required maxLength={300} value={title} onChange={(e) => setTitle(e.target.value)} onFocus={(e) => e.target.select()} /></label>
        <p className="hint">{tr("The title inside the translated book stays the same.")}</p>
        <Problem>{act.error}</Problem>
        <button className="main" disabled={act.busy || !title.trim()}>{tr("Save")}</button>
      </form>
    </Drawer>
  );
}
