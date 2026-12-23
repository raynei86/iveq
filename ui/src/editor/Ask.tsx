import { type Key, rich, tr } from "../lib/i18n";
import { useEffect, useRef } from "react";
import type { ParagraphView, PassageQuestion } from "../bindings";
import { call } from "../ipc/client";
import { Problem, useAction } from "../parts/basics";
import { asking, useAsking } from "./asking";
import { Marked, Proposed, refresh } from "./Row";

const OFTEN: Key[] = ["Why this wording?", "How else could this be said?", "What does the original say exactly?"];

/** Questions to the model about one passage, or about the words marked in it. */
export function Ask({ book, p, close }: { book: string; p: ParagraphView; close: () => void }) {
  const t = useAsking(book, p.id);
  const box = useRef<HTMLDivElement>(null);
  const act = useAction();
  const [current, older] = [p.questions.filter((q) => q.current), p.questions.filter((q) => !q.current)];
  const send = (question: string) => void asking.send(book, p.id, question);
  // The newest answer comes into sight, with room for the field below it.
  useEffect(() => {
    const newest = [...box.current!.querySelectorAll(":scope > .turn-of")].at(-1) ?? box.current!.querySelector("form");
    newest?.scrollIntoView({ block: "nearest" });
  }, [current.length, t.waiting]);
  const use = (text: string) => act.run(async () => {
    await call("paragraph_save", { paragraphId: p.id, text, expectedRevision: p.revision });
    await refresh();
  });
  const drop = (id: number) => act.run(async () => { await call("passage_question_delete", { id }); await refresh(); });
  const about = (marked: string | null) => marked && <small>{rich("About “{text}”", { text: <span lang="und">{marked}</span> })}</small>;
  const turn = (q: PassageQuestion) => (
    <div key={q.id} className="turn-of">
      {about(q.marked)}
      <p><strong lang="und">{q.question}</strong></p>
      <p className="answer" lang="und">{q.answer}</p>
      {q.suggestion && <blockquote>{q.current ? <Proposed from={p.translatedText} to={q.suggestion} tokens={p.tokens} /> : <Marked text={q.suggestion} tokens={p.tokens} />}</blockquote>}
      {q.suggestion === p.translatedText && q.suggestion && <p className="good">{tr("The passage now reads like this.")}</p>}
      <div className="row small">
        {q.current && q.suggestion && q.suggestion !== p.translatedText && <button disabled={act.busy} onClick={() => void use(q.suggestion!)}>{tr("Use this text")}</button>}
        <button className="quiet" disabled={act.busy} onClick={() => void drop(q.id)}>{tr("Delete")}</button>
      </div>
    </div>
  );
  return (
    <div className="ask" ref={box}>
      {older.length > 0 && <details><summary>{tr("Earlier questions ({n})", { n: older.length })}</summary>
        <p className="hint">{tr("These were about an earlier version of the text.")}</p>{older.map(turn)}</details>}
      {current.map(turn)}
      <Problem>{act.error}</Problem>
      {t.waiting && <div className="turn-of">{about(t.marked)}<p><strong>{t.waiting}</strong></p>
        <div className="row small"><span className="hint" role="status">{tr("Thinking…")}</span><button onClick={() => void asking.stop(book, p.id)}>{tr("Stop")}</button></div></div>}
      <form onSubmit={(e) => { e.preventDefault(); send(t.text); }}
        onKeyDown={(e) => {
          if (e.key === "Escape" && !e.nativeEvent.isComposing) { e.stopPropagation(); close(); }
        }}>
        {!t.waiting && (t.marked
          ? <p className="hint">{about(t.marked)} <button type="button" className="link" onClick={() => asking.point(book, p.id, null)}>{tr("Ask about the whole passage")}</button></p>
          : <p className="hint">{tr("This is about the whole passage. Mark words in it to ask about just those.")}</p>)}
        {current.length === 0 && !t.waiting && <div className="row small">{OFTEN.map((q) => <button type="button" key={q} onClick={() => send(tr(q))}>{tr(q)}</button>)}</div>}
        <label>{current.length ? tr("Ask more") : tr("Your question")}
          <textarea autoFocus rows={2} maxLength={1000} required value={t.text} onChange={(e) => asking.write(book, p.id, e.target.value)}
            onKeyDown={(e) => {
              // While an input method is open, Enter only chooses a word.
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send(t.text); }
            }} /></label>
        <Problem>{t.error}</Problem>
        <div className="row small"><button className="main" disabled={!!t.waiting || !t.text.trim()}>{tr("Ask")}</button><button type="button" onClick={close}>{tr("Close")}</button></div>
      </form>
    </div>
  );
}
