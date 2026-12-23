import { type Key, fromApp, tr } from "../lib/i18n";
import { useState } from "react";
import type { ReaderQuestion, RenamePreview } from "../bindings";
import { call } from "../ipc/client";
import { client, explain, useQuestions } from "../lib/state";
import { Drawer, Problem, useAction } from "./basics";
import { ConfirmRename } from "./Passage";

const PRONOUNS: Record<string, Key> = { "he/him": "He", "she/her": "She", "they/them": "They" };

export function Questions({ book, close }: { book: string; close: () => void }) {
  const q = useQuestions(book);
  const [rename, setRename] = useState<RenamePreview | null>(null);
  const done = () => { setRename(null); void client.invalidateQueries({ queryKey: ["questions"] }); void client.invalidateQueries({ queryKey: ["book"] }); };
  return (
    <Drawer title={tr("Questions")} onClose={close}>
      <p className="hint">{tr("Your answers keep names and people consistent in the rest of the book. Skip any you are not sure about.")}</p>
      <Problem>{q.error && explain(q.error)}</Problem>
      {rename ? <ConfirmRename preview={rename} close={done} cancel={done} /> : <>
        {q.data?.map((x) => <Question key={x.id} q={x} answered={(r) => { if (r) setRename(r); else done(); }} />)}
        {q.data?.length === 0 && <><p>{tr("No open questions.")}</p><button className="main" onClick={close}>{tr("Back to the book")}</button></>}
      </>}
    </Drawer>
  );
}

function Question({ q, answered }: { q: ReaderQuestion; answered: (r: RenamePreview | null) => void }) {
  const [text, setText] = useState(q.bestGuess);
  const act = useAction();
  const answer = (a: string) => act.run(async () => answered(await call("question_answer", { id: q.id, answer: a })));
  const skip = () => act.run(async () => { await call("question_dismiss", { id: q.id }); answered(null); });
  return (
    <section className="question">
      <h3>{fromApp(q.prompt)} <small>{q.sourceTerm}</small></h3>
      {q.example && <blockquote>{q.example}</blockquote>}
      {q.kind === "pronouns" ? (
        <div className="row">{q.options.map((o) => <button key={o} disabled={act.busy} onClick={() => void answer(o)}>{PRONOUNS[o] ? tr(PRONOUNS[o]) : o}</button>)}<button className="quiet" disabled={act.busy} onClick={() => void skip()}>{tr("Skip")}</button></div>
      ) : (
        <form className="row" onSubmit={(e) => { e.preventDefault(); void answer(text); }}>
          <input aria-label={fromApp(q.prompt)} value={text} onChange={(e) => setText(e.target.value)} required />
          <button className="main" disabled={act.busy}>{text.trim() === q.bestGuess ? tr("Yes, keep it") : tr("Use this")}</button>
          <button type="button" className="quiet" disabled={act.busy} onClick={() => void skip()}>{tr("Skip")}</button>
        </form>
      )}
      <Problem>{act.error}</Problem>
    </section>
  );
}
