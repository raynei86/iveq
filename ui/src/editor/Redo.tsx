import { useEffect, useRef, useState } from "react";
import type { AppError, ParagraphView } from "../bindings";
import { call } from "../ipc/client";
import { rich, tr } from "../lib/i18n";
import { useTarget } from "../lib/target";
import { Problem, useAction } from "../parts/basics";
import { marked, scopeFor } from "./logic";
import { redoing, useRedoing } from "./redoing";
import { Proposed, refresh } from "./Row";

/** Asks for a new translation of the marked words, the passage, or several passages. */
export function RedoForm({ book, p, close }: { book: string; p: ParagraphView; close: () => void }) {
  const lang = useTarget();
  // Read before the field takes the focus, and with it the marking.
  const [scope, setScope] = useState(() => scopeFor(p.id));
  const [wish, setWish] = useState("");
  const box = useRef<HTMLFormElement>(null);
  useEffect(() => {
    // `autoFocus` would scroll as well, and typing stops a smooth scroll halfway: both push the passage out of sight.
    box.current?.querySelector("textarea")?.focus({ preventScroll: true });
    box.current?.closest(".pair")?.scrollIntoView({ block: "nearest", behavior: "instant" });
    // Words marked while the form is open are what it is about.
    const mark = () => { if (marked()) setScope(scopeFor(p.id)); };
    document.addEventListener("mouseup", mark);
    return () => document.removeEventListener("mouseup", mark);
  }, [p.id]);
  const send = () => { void redoing.send(book, scope, p.revision, wish.trim()); close(); };
  const n = scope.passages.length;
  const all = <button type="button" className="link" onClick={() => setScope({ passages: [p.id], words: null })}>{tr("Translate the whole passage")}</button>;
  return (
    <form ref={box} onSubmit={(e) => { e.preventDefault(); send(); }} onKeyDown={(e) => {
      if (e.nativeEvent.isComposing) return;
      if (e.key === "Escape") { e.stopPropagation(); close(); }
      if (e.key === "Enter" && !e.shiftKey && e.target instanceof HTMLTextAreaElement) { e.preventDefault(); e.stopPropagation(); send(); }
    }}>
      <p className="hint">{scope.words ? <>{rich("Only “{text}” will change.", { text: <span lang={lang}>{scope.words.text}</span> })} {all}</>
        : n > 1 ? <>{tr("The {n} marked passages will be translated again.", { n })} {all}</>
          : tr("The whole passage will be translated again. Mark words in the translation to change only those.")}</p>
      <label>{tr("What should change?")} ({tr("optional")})<textarea rows={2} maxLength={1000} value={wish} onChange={(e) => setWish(e.target.value)} /></label>
      <div className="row small"><button className="main">{tr("Translate again")}</button><button type="button" onClick={close}>{tr("Cancel")}</button></div>
    </form>
  );
}

/** The new text beside what it would change. Nothing is saved until a person says so. */
export function Redone({ book, p, done }: { book: string; p: ParagraphView; done: () => void }) {
  const r = useRedoing(book, p.id);
  const act = useAction();
  const box = useRef<HTMLDivElement>(null);
  const ready = r.text !== null && r.revision === p.revision;
  useEffect(() => { if (ready) box.current?.closest(".pair.active")?.scrollIntoView({ block: "nearest" }); }, [ready]);
  if (r.waiting) return <div className="row small"><span className="hint" role="status">{tr("Being translated again")}</span><button onClick={() => void redoing.stop()}>{tr("Stop")}</button></div>;
  if (r.problem) return <div className="remark"><Problem>{r.problem}</Problem><div className="row small"><button onClick={() => { redoing.drop(book, [p.id]); done(); }}>{tr("Close")}</button></div></div>;
  // The passage has been changed since, so the comparison would be wrong.
  if (!ready) return null;
  const open = redoing.open(book, p.id);
  const use = (list: typeof open) => act.run(async () => {
    try {
      for (const one of list) {
        try {
          await call("paragraph_save", { paragraphId: one.id, text: one.text!, expectedRevision: one.revision });
        } catch (e) {
          // Someone changed this one in the meantime; their text stays.
          if ((e as AppError).code !== "revision_conflict") throw e;
        }
        redoing.drop(book, [one.id]);
      }
    } finally {
      await refresh();
    }
    done();
  });
  return (
    <div className="remark redone" ref={box}>
      <p><strong role="status">{tr("New translation")}</strong></p>
      <blockquote><Proposed from={p.translatedText} to={r.text!} tokens={p.tokens} /></blockquote>
      <Problem>{act.error}</Problem>
      <div className="row small">
        <button className="main" disabled={act.busy} onClick={() => void use(open.filter((o) => o.id === p.id))}>{tr("Use this text")}</button>
        <button disabled={act.busy} onClick={() => { redoing.drop(book, [p.id]); done(); }}>{tr("Keep the old text")}</button>
        {open.length > 1 && <button disabled={act.busy} onClick={() => void use(open)}>{tr("Use all {n} new texts", { n: open.length })}</button>}
      </div>
    </div>
  );
}
