import { type Key, rich, tr } from "../lib/i18n";
import { useEffect, useRef } from "react";
import type { ParagraphView } from "../bindings";
import { call } from "../ipc/client";
import { Problem, useAction } from "../parts/basics";
import { asking, useThread } from "./asking";
import { Marked, refresh } from "./Row";

const OFTEN: Key[] = ["Why this wording?", "How else could this be said?", "What does the original say exactly?"];

/** Questions to the model about one passage, or about the words marked in it. */
export function Ask({ book, p, close }: { book: string; p: ParagraphView; close: () => void }) {
  const t = useThread(book, p.id);
  const box = useRef<HTMLDivElement>(null);
  const act = useAction();
  const send = (question: string) => void asking.send(book, p.id, question);
  // The newest answer comes into sight, with room for the field below it.
  useEffect(() => {
    const newest = [...box.current!.querySelectorAll(".turn-of")].at(-1) ?? box.current!.querySelector("form");
    newest?.scrollIntoView({ block: "nearest" });
  }, [t.turns.length, t.waiting]);
  const use = (text: string, revision: number) => act.run(async () => {
    await call("paragraph_save", { paragraphId: p.id, text, expectedRevision: revision });
    await refresh();
  });
  const about = (marked: string | null) => marked && <small>{rich("About “{text}”", { text: <span lang="und">{marked}</span> })}</small>;
  return (
    <div className="ask" ref={box}>
      {t.turns.map((x, i) => (
        <div key={i} className="turn-of">
          {about(x.marked)}
          <p><strong>{x.question}</strong></p>
          <p className="answer" lang="und">{x.answer}</p>
          {x.suggestion && <blockquote><Marked text={x.suggestion} tokens={p.tokens} /></blockquote>}
          {x.suggestion && (p.translatedText === x.suggestion ? <p className="good">{tr("The passage now reads like this.")}</p>
            : p.revision !== x.revision ? <p className="hint">{tr("The passage has changed since this answer.")}</p>
              : <div className="row small"><button disabled={act.busy} onClick={() => void use(x.suggestion!, x.revision)}>{tr("Use this text")}</button></div>)}
        </div>
      ))}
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
        {t.turns.length === 0 && !t.waiting && <div className="row small">{OFTEN.map((q) => <button type="button" key={q} onClick={() => send(tr(q))}>{tr(q)}</button>)}</div>}
        <label>{t.turns.length ? tr("Ask more") : tr("Your question")}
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
