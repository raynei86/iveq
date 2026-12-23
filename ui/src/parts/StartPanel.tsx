import { fromApp, joined, tr } from "../lib/i18n";
import { useState } from "react";
import type { ProjectOverview } from "../bindings";
import { call } from "../ipc/client";
import { client, money, useEstimate, useStages } from "../lib/state";
import { Problem, useAction } from "./basics";
import { EarlierVolumes } from "./Series";

export const EMPTY_SCOPE = { chapterIds: [], chunkIds: [], onlyParagraphIds: [], waitForOffPeak: false, wholeBook: null };

export function StartPanel({ book, setup }: { book: ProjectOverview; setup: () => void }) {
  const estimate = useEstimate(book.id);
  const stages = useStages();
  const [limit, setLimit] = useState("");
  const [whole, setWhole] = useState(book.wholeBook);
  const act = useAction();
  const needsSetup = stages.isSuccess && stages.data.length === 0;
  const begin = () => act.run(async () => {
    const dollars = Number.parseFloat(limit);
    const spendingLimitMicros = dollars > 0 ? Math.round(dollars * 1e6) : null;
    await call("job_start", { kind: "translate", scope: { ...EMPTY_SCOPE, spendingLimitMicros, wholeBook: whole } });
    await client.invalidateQueries({ queryKey: ["book"] });
  });
  const e = estimate.data;
  return (
    <section className="start">
      <h2>{tr("Translate this book")}</h2>
      <p>{joined([tr("{n} section.|{n} sections.", { n: book.chapters.length }), tr("iveq translates the first chapter, then stops to ask you about names. After that it stays two chapters ahead of you as you read.")])}</p>
      {book.targetLang === "en" && <EarlierVolumes book={book.id} />}
      {needsSetup ? (
        <><p>{tr("First, choose the AI service that does the translating.")}</p><button className="main" onClick={setup}>{tr("Set up a service")}</button></>
      ) : (
        <form onSubmit={(ev) => { ev.preventDefault(); void begin(); }}>
          <label className="tick"><input type="checkbox" checked={whole} onChange={(ev) => setWhole(ev.target.checked)} />
            <span>{tr("Translate the whole book without waiting for me")}<small>{tr("You can also choose this later.")}</small></span></label>
          {e && <p className="cost"><strong>{e.highMicros === 0 && e.assumptions.length === 1 ? tr("Free") : e.highMicros === 0 ? tr("Cost unknown") : tr("About {low} to {high}", { low: money(e.lowMicros), high: money(e.highMicros) })}</strong> <small>{joined([e.highMicros > 0 && tr("For the whole book."), ...e.assumptions.map(fromApp)])}</small></p>}
          <label>{tr("Stop at this amount")} <span className="hint">{tr("in US dollars, optional")}</span>
            <input type="number" inputMode="decimal" min="0.01" step="0.01" value={limit} onChange={(ev) => setLimit(ev.target.value)} placeholder={tr("No limit")} /></label>
          <Problem>{act.error}</Problem>
          <button className="main" disabled={act.busy}>{act.busy ? tr("Starting…") : tr("Start translating")}</button>
          <p className="hint">{tr("This is a machine translation. iveq checks it and marks passages it is unsure of, but some mistakes may go unnoticed.")}</p>
        </form>
      )}
    </section>
  );
}
