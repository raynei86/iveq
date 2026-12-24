import { fromApp, joined, tr } from "../lib/i18n";
import { useState } from "react";
import type { CostEstimate, ProjectOverview } from "../bindings";
import { call } from "../ipc/client";
import { busyHours } from "../lib/hours";
import { client, money, useEstimate, useRun, useStages } from "../lib/state";
import { Problem, useAction } from "./basics";
import { Other } from "./Other";
import { EarlierVolumes } from "./Series";

export const EMPTY_SCOPE = { chapterIds: [], chunkIds: [], onlyParagraphIds: [], waitForOffPeak: null, wholeBook: null };

/** The most it should cost, without busy hours if those are left out. */
export const highest = (e: CostEstimate, wait: boolean) => (wait && e.canWait ? e.highMicros / e.peakFactor : e.highMicros);

export function StartPanel({ book, setup }: { book: ProjectOverview; setup: () => void }) {
  const estimate = useEstimate(book.id);
  const stages = useStages();
  const [limit, setLimit] = useState("");
  const [whole, setWhole] = useState(book.wholeBook);
  const [wait, setWait] = useState(book.waitForOffPeak);
  const { other } = useRun(book.id);
  const act = useAction();
  const needsSetup = stages.isSuccess && stages.data.length === 0;
  const begin = () => act.run(async () => {
    const dollars = Number.parseFloat(limit);
    const spendingLimitMicros = dollars > 0 ? Math.round(dollars * 1e6) : null;
    await call("job_start", { kind: "translate", scope: { ...EMPTY_SCOPE, spendingLimitMicros, wholeBook: whole, waitForOffPeak: wait } });
    await client.invalidateQueries({ queryKey: ["book"] });
  });
  const e = estimate.data;
  return (
    <section className="start">
      <h2>{tr("Translate this book")}</h2>
      <p>{joined([tr("{n} section.|{n} sections.", { n: book.chapters.filter((c) => !c.leftOut).length }), !whole && tr("iveq translates the first chapter, then stops to ask you about names. After that it stays two chapters ahead of you as you read.")])}</p>
      <EarlierVolumes book={book.id} target={book.targetLang} />
      {needsSetup ? (
        <><p>{tr("First, choose the AI service that does the translating.")}</p><button className="main" onClick={setup}>{tr("Set up a service")}</button></>
      ) : (
        <form onSubmit={(ev) => { ev.preventDefault(); void begin(); }}>
          <label className="tick"><input type="checkbox" checked={whole} onChange={(ev) => setWhole(ev.target.checked)} />
            <span>{tr("Translate the whole book without waiting for me")}<small>{joined([tr("iveq then does not stop to ask you about names, so some may be wrong. You may have to check and correct them afterwards, and translating passages again can cost extra."), tr("You can also choose this later.")])}</small></span></label>
          {e && <p className="cost"><strong>{e.highMicros === 0 && e.assumptions.length === 1 ? tr("Free") : e.highMicros === 0 ? tr("Cost unknown") : tr("About {low} to {high}", { low: money(e.lowMicros), high: money(highest(e, wait)) })}</strong> <small>{joined([e.highMicros > 0 && tr("For the whole book."), ...e.assumptions.map(fromApp), highest(e, wait) > 0 && e.peakFactor > 1 && !(wait && e.canWait) && tr("The higher amount applies when the provider charges more at busy hours.")])}</small></p>}
          {e?.canWait && <label className="tick"><input type="checkbox" checked={wait} onChange={(ev) => setWait(ev.target.checked)} />
            <span>{tr("Wait for cheaper hours")}<small>{tr("DeepSeek charges double during working hours in China. In your time, that is {a}–{b} and {c}–{d}.", busyHours())}</small></span></label>}
          <label>{tr("Stop at this amount")} <span className="hint">{tr("in US dollars, optional")}</span>
            <input type="number" inputMode="decimal" min="0.01" step="0.01" value={limit} onChange={(ev) => setLimit(ev.target.value)} placeholder={tr("No limit")} /></label>
          <Problem>{act.error}</Problem>
          {other && <Other run={other} />}
          <button className="main" disabled={act.busy || !!other}>{act.busy ? tr("Starting…") : tr("Start translating")}</button>
          <p className="hint">{tr("This is a machine translation. iveq checks it and marks passages it is unsure of, but some mistakes may go unnoticed.")}</p>
        </form>
      )}
    </section>
  );
}
