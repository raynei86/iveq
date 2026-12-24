import { currentLang, type Key, fromApp, listed, rich, showDate, tr } from "../lib/i18n";
import { useTarget } from "../lib/target";
import { useEffect, useMemo, useRef, useState } from "react";
import type { AppError, ChunkView, ParagraphView, QaIssue, Reading, ReviewComment, TextOrigin, TokenBadge, TokenIssue, TranslatorNote } from "../bindings";
import { call } from "../ipc/client";
import { client, explain } from "../lib/state";
import { Problem, useAction } from "../parts/basics";
import { Note } from "../parts/Note";
import { Field, type FieldHandle } from "./Field";
import { Ask } from "./Ask";
import { asking, useAsking } from "./asking";
import { changes } from "./changes";
import { drafts, insertion, marked, markedIn, repairs, withoutToken } from "./logic";
import { Redone, RedoForm } from "./Redo";
import { findTokens, TOKEN } from "./tokens";

const REMARKS: Record<string, Key> = {
  mistranslation: "Wrong meaning", omission: "Something is missing", glossary_violation: "Does not follow the glossary",
  unnatural_dialogue: "Unnatural dialogue", cadence: "Rhythm", tone_drift: "Tone",
  all_paragraphs_present: "Not translated", tokens_valid: "Damaged formatting", no_source_script_leak: "Left in the original script", length_ratio_ok: "Unusual length", names_consistent: "Name written differently",
};
export type Mode = "ask" | "redo" | "read" | "edit" | "comment" | "note" | "history";
export const refresh = () => Promise.all(["rows", "tree", "chapter"].map((k) => client.invalidateQueries({ queryKey: [k] })));
const labels = (t: TokenBadge[]) => Object.fromEntries(t.map((b) => [b.token, fromApp(b.label)]));

/** Stored text with its formatting shown as badges. */
export function Marked({ text, tokens }: { text: string; tokens: TokenBadge[] }) {
  const names = labels(tokens);
  const out: React.ReactNode[] = [];
  let at = 0;
  for (const t of findTokens(text)) {
    out.push(text.slice(at, t.from), <span key={t.from} className={`tok tok-${t.role}`}>{t.role === "close" ? "›" : `${names[t.id] ?? fromApp("style")}${t.role === "open" ? "‹" : ""}`}</span>);
    at = t.to;
  }
  return <>{out}{text.slice(at)}</>;
}

/** A proposed text, showing what it would change in the one there is. */
export function Proposed({ from, to, tokens }: { from: string | null; to: string; tokens: TokenBadge[] }) {
  const list = useMemo(() => changes(from ?? "", to), [from, to]);
  if (!list) return <Marked text={to} tokens={tokens} />;
  return <>{list.map((c, i) => {
    const text = <Marked key={i} text={c.text} tokens={tokens} />;
    return c.kind === "same" ? text : c.kind === "gone" ? <del key={i}>{text}</del> : <ins key={i}>{text}</ins>;
  })}</>;
}

interface Props {
  book: string; part: ChunkView; p: ParagraphView; active: boolean; mode: Mode;
  find: (line?: string) => void; addTerm: () => void; bookmark: () => void; select: () => void; setMode: (m: Mode) => void; approve: () => Promise<void>;
}

export function Row({ book, part, p, active, mode, find, addTerm, bookmark, select, setMode, approve }: Props) {
  const lang = useTarget();
  const draft = active || p.translatedText !== null ? drafts.get(book, p.id) : null;
  const now = useAsking(book, p.id);
  // Only while it says something about the text as it is.
  const answered = p.questions.some((q) => q.current);
  const ask = () => { asking.point(book, p.id, marked()); setMode("ask"); };
  // While asking, newly marked words become the subject of the next question.
  const [words, setWords] = useState<string | null>(null);
  const inText = () => { const m = markedIn(); return m && !m.source ? m.text : null; };
  const addNote = () => { setWords(inText()); setMode("note"); };
  // The titles and passages without a part have nothing to be translated with.
  const canRedo = part.id !== part.chapterId && (p.translatedText !== null || part.status === "qa_failed_deterministic");
  // Selecting a passage hides the buttons of the one before, which moves the page. While
  // the mouse is down that would mark other words than the person means, so it waits.
  const pressed = useRef(false);
  const press = (e: React.MouseEvent) => {
    if (active || e.button !== 0) return;
    pressed.current = true;
    window.addEventListener("mouseup", () => { pressed.current = false; select(); }, { once: true });
  };
  const point = () => {
    if (mode === "note" && inText()) setWords(inText());
    const text = mode === "ask" && !now.waiting && marked();
    if (text) asking.point(book, p.id, text);
  };
  const classes = ["pair", p.kind, active && "active", p.issues.some((i) => i.severity === "major") && part.status !== "approved" && "flagged"].filter(Boolean).join(" ");
  return (
    <div id={p.id} className={classes} role="group" aria-label={tr("Passage {n}", { n: p.id.split("_p")[1]! })} tabIndex={active ? 0 : -1} onFocus={() => { if (!active && !pressed.current) select(); }} onMouseDown={press} onMouseUp={point}>
      <p className="source" lang="und"><Marked text={p.sourceText} tokens={p.tokens} /></p>
      <div className="target" lang={lang}>
        {mode === "edit" ? <Edit book={book} p={p} close={() => setMode("read")} approve={approve} note={(w) => { setWords(w); setMode("note"); }} /> : (
          <p onClick={() => { if (mode !== "note" && window.getSelection()?.isCollapsed !== false) { select(); setMode("edit"); } }}>
            {p.translatedText === null ? <span className="hint">{part.status === "qa_failed_deterministic" ? tr("Could not be translated") : tr("Not translated yet")}</span> : <Marked text={p.translatedText} tokens={p.tokens} />}
          </p>
        )}
        {(p.humanEdited || draft || answered || p.bookmarked) && mode !== "edit" && <small className="marks">{listed([p.humanEdited && tr("Your text"), draft && tr("unsaved draft"), answered && tr("AI answer"), p.bookmarked && tr("Bookmarked")])}</small>}
        {mode !== "edit" && p.readings.map((r) => <Above key={r.id} r={r} active={active && mode === "read"} />)}
        {mode !== "edit" && p.notes.map((n) => <ReaderNote key={n.id} n={n} p={p} active={active && mode === "read"} />)}
        {p.repeats.map((r) => (
          <small key={r.line} className="repeat"><button className="link" tabIndex={active ? 0 : -1} title={r.line} onClick={() => find(r.line)}>{tr("Also in {n} other passage|Also in {n} other passages", { n: r.others })}</button>
            {r.differs && <span className="note">{tr("translated differently")}</span>}</small>
        ))}
        {part.status !== "approved" && p.issues.map((i) => <Issue key={i.id} i={i} p={p} />)}
        {p.comments.map((c) => <Comment key={c.id} c={c} p={p} />)}
        {mode === "comment" && <AddComment p={p} close={() => setMode("read")} />}
        {mode === "note" && (words
          ? <NoteForm p={p} words={words} start="" close={() => setMode("read")} submit={(body) => call("note_add", { paragraphId: p.id, words, body })} />
          : <div className="row small"><span className="hint" role="status">{tr("Mark the words in the translation that the footnote is about.")}</span><button onClick={() => setMode("read")}>{tr("Cancel")}</button></div>)}
        {mode === "ask" && <Ask book={book} p={p} close={() => setMode("read")} />}
        {mode === "redo" && canRedo && <RedoForm book={book} p={p} close={() => setMode("read")} />}
        {mode !== "redo" && <Redone book={book} p={p} done={() => { if (active) setMode("read"); }} />}
        {mode === "history" && <History p={p} close={() => setMode("read")} />}
        {active && mode === "read" && (
          <div className="row small">
            <button onClick={() => setMode("edit")}>{draft ? tr("Continue editing") : tr("Edit")}</button>
            {part.id !== part.chapterId && <button onClick={() => setMode("comment")}>{tr("Comment")}</button>}
            {canRedo && <button onMouseDown={(e) => e.preventDefault()} onClick={() => setMode("redo")}>{tr("Translate again")}</button>}
            <button onMouseDown={(e) => e.preventDefault()} onClick={ask}>{tr("Ask AI")}</button>
            {p.translatedText !== null && <button onMouseDown={(e) => e.preventDefault()} onClick={addNote}>{tr("Add footnote")}</button>}
            <button onMouseDown={(e) => e.preventDefault()} onClick={() => find()}>{tr("Find in the book")}</button>
            <button onMouseDown={(e) => e.preventDefault()} onClick={addTerm}>{tr("Add to glossary")}</button>
            <button onClick={bookmark}>{p.bookmarked ? tr("Remove bookmark") : tr("Bookmark")}</button>
            {p.revision > 1 && <button onClick={() => setMode("history")}>{tr("Earlier versions")}</button>}
          </div>
        )}
      </div>
    </div>
  );
}

/** Without `approve`, the text can only be saved. `note` goes on to a footnote. */
export function Edit({ book, p, close, approve, note }: { book: string; p: ParagraphView; close: () => void; approve?: () => Promise<void>; note?: (words: string | null) => void }) {
  const [start] = useState(() => drafts.get(book, p.id) ?? { text: p.translatedText ?? "", revision: p.revision });
  const [text, setText] = useState(start.text);
  const [issues, setIssues] = useState<TokenIssue[]>([]);
  // The version these edits were made to. Someone or something may move it on.
  const [base, setBase] = useState(start.revision);
  const field = useRef<FieldHandle>(null);
  const act = useAction();
  const names = labels(p.tokens);
  const conflict = p.revision !== base;
  useEffect(() => {
    if (text === (p.translatedText ?? "")) drafts.drop(book, p.id);
    else drafts.set(book, p.id, { text, revision: base });
    const t = setTimeout(() => void call("tokens_validate", { paragraphId: p.id, text }).then(setIssues, () => undefined), 200);
    return () => clearTimeout(t);
  }, [text, base]);
  // Buttons and warnings below the text must not end up outside the window.
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => { box.current?.scrollIntoView({ block: "nearest" }); }, [issues.length, conflict]);
  const save = (then?: () => Promise<void>, leave = close) => act.run(async () => {
    if (conflict) return;
    try {
      await call("paragraph_save", { paragraphId: p.id, text, expectedRevision: base });
    } catch (e) {
      const { code, details } = e as AppError;
      if (code === "tokens_invalid" && Array.isArray(details)) { setIssues(details as unknown as TokenIssue[]); return; }
      if (code === "revision_conflict") { await refresh(); return; }
      throw e;
    }
    drafts.drop(book, p.id);
    await then?.();
    await refresh();
    leave();
  });
  // A footnote belongs to words in the saved text, so changes are saved first.
  const footnote = () => {
    const m = markedIn(), words = m && !m.source ? m.text : null;
    if (text === (p.translatedText ?? "")) note!(words);
    else void save(undefined, () => note!(words));
  };
  const discard = () => { drafts.drop(book, p.id); close(); };
  return (
    <div className="edit" ref={box}>
      <Field ref={field} text={start.text} labels={names} onChange={setText} onSave={() => void save()} onSaveAndApprove={() => void save(approve)} onLeave={close} />
      {conflict && (
        <div className="notice" role="alert">
          <p>{tr("This passage changed while you were editing. It now reads:")}</p>
          <blockquote><Marked text={p.translatedText ?? ""} tokens={p.tokens} /></blockquote>
          <div className="row small"><button onClick={() => setBase(p.revision)}>{tr("Keep editing mine")}</button><button onClick={discard}>{tr("Use this one")}</button></div>
        </div>
      )}
      {repairs(issues, text).map((r) => {
        const badge = p.tokens.find((t) => t.token === r.token);
        return r.fix === "insert" && badge
          ? <p className="note" key={r.token}>{rich("The “{label}” badge is missing. {link}", { label: fromApp(badge.label), link: <button className="link" onClick={() => field.current!.insert((s) => insertion(r.token, badge.paired, s))}>{tr("Insert it here")}</button> })}</p>
          : <p className="note" key={r.token}>{rich("A “{label}” badge is damaged or in the wrong place. {link}", { label: fromApp(badge?.label ?? "style"), link: <button className="link" onClick={() => field.current!.replace(withoutToken(text, r.token))}>{tr("Take it out")}</button> })}</p>;
      })}
      <Problem>{act.error}</Problem>
      <div className="row small">
        <button className="main" disabled={act.busy || conflict || issues.length > 0} onClick={() => void save()}>{tr("Save")}</button>
        {approve && <button disabled={act.busy || conflict || issues.length > 0} onClick={() => void save(approve)}>{tr("Save and approve part")}</button>}
        {note && p.translatedText !== null && <button disabled={act.busy || conflict || issues.length > 0} onMouseDown={(e) => e.preventDefault()} onClick={footnote}>{tr("Add footnote")}</button>}
        <button className="quiet" onClick={discard}>{tr("Discard")}</button>
      </div>
    </div>
  );
}

/** A second reading that the saved book prints above some words. */
function Above({ r, active }: { r: Reading; active: boolean }) {
  const lang = useTarget();
  const [text, setText] = useState<string | null>(null);
  const act = useAction();
  const save = () => act.run(async () => { await call("reading_change", { id: r.id, reading: text! }); await refresh(); setText(null); });
  const remove = () => act.run(async () => { await call("reading_remove", { id: r.id }); await refresh(); });
  return (
    <div className="reading">
      <span lang={lang}><ruby>{r.words}<rp>（</rp><rt>{r.reading}</rt><rp>）</rp></ruby></span>
      {!r.placed && <span className="note">{tr("These words are no longer in the text, so the book will not show this reading.")}</span>}
      {active && text === null && <>
        <button className="link" onClick={() => setText(r.reading)}>{tr("Change reading")}</button>
        <button className="link" disabled={act.busy} onClick={() => void remove()}>{tr("Remove reading")}</button>
      </>}
      {active && text !== null && (
        <form className="row small" onSubmit={(e) => { e.preventDefault(); void save(); }} onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); setText(null); } }}>
          <input autoFocus required maxLength={40} lang={lang} aria-label={tr("Reading above {words}", { words: r.words })} value={text} onChange={(e) => setText(e.target.value)} />
          <button className="main" disabled={act.busy}>{tr("Save")}</button><button type="button" onClick={() => setText(null)}>{tr("Cancel")}</button>
        </form>
      )}
      <Problem>{act.error}</Problem>
    </div>
  );
}

/** A note for the reader of the saved book. */
function ReaderNote({ n, p, active }: { n: TranslatorNote; p: ParagraphView; active: boolean }) {
  const lang = useTarget();
  const [editing, setEditing] = useState(false);
  const act = useAction();
  if (editing) return <NoteForm p={p} words={n.words} start={n.body} close={() => setEditing(false)} submit={(body) => call("note_change", { id: n.id, body })} />;
  return (
    <div className="remark reader-note">
      <p><strong>{tr("Footnote for readers")}{currentLang() === "en" ? "." : "："}</strong> <span lang={lang}><b>{n.words}</b> {n.body}</span></p>
      {!n.placed && <p className="note">{tr("These words are no longer in the text, so the book will not have this note.")}</p>}
      <Problem>{act.error}</Problem>
      {active && <div className="row small"><button onClick={() => setEditing(true)}>{tr("Edit footnote")}</button><button disabled={act.busy} onClick={() => void act.run(async () => { await call("note_remove", { id: n.id }); await refresh(); })}>{tr("Delete footnote")}</button></div>}
    </div>
  );
}

function NoteForm({ p, words, start, submit, close }: { p: ParagraphView; words: string; start: string; submit: (body: string) => Promise<unknown>; close: () => void }) {
  const lang = useTarget();
  const [body, setBody] = useState(start);
  const [nothing, setNothing] = useState(false);
  const act = useAction();
  const draft = useAction();
  const save = () => act.run(async () => { await submit(body); await refresh(); close(); });
  const suggest = () => draft.run(async () => {
    const text = await call("note_draft", { paragraphId: p.id, words });
    setNothing(text === null);
    if (text !== null) setBody(text);
  });
  return (
    <form className="note-form" onSubmit={(e) => { e.preventDefault(); void save(); }} onKeyDown={(e) => {
      if (e.key === "Escape" && !e.nativeEvent.isComposing) { e.stopPropagation(); close(); }
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && body.trim()) { e.preventDefault(); e.stopPropagation(); void save(); }
    }}>
      <p className="hint">{rich("About “{text}”", { text: <span lang={lang}>{words}</span> })}</p>
      <label>{tr("Footnote for readers")}<textarea autoFocus rows={3} maxLength={2000} required lang={lang} readOnly={draft.busy} value={body} onChange={(e) => setBody(e.target.value)} /></label>
      {nothing && <p className="hint" role="status">{tr("The AI has nothing certain to say about these words.")}</p>}
      {body !== "" && body !== start && !nothing && <p className="hint">{tr("Check facts before you save. Readers cannot tell when a note is wrong.")}</p>}
      <Problem>{draft.error ?? act.error}</Problem>
      <div className="row small">
        <button className="main" disabled={act.busy || draft.busy || !body.trim()}>{tr("Save footnote")}</button>
        {body === "" && <button type="button" disabled={draft.busy} onClick={() => void suggest()}>{draft.busy ? tr("Drafting…") : tr("Draft with AI")}</button>}
        <button type="button" onClick={close}>{tr("Cancel")}</button>
      </div>
    </form>
  );
}

function Issue({ i, p }: { i: QaIssue; p: ParagraphView }) {
  const act = useAction();
  const accept = () => act.run(async () => { await call("issue_accept", { issueId: i.id }); await refresh(); });
  const dismiss = () => act.run(async () => { await call("issue_dismiss", { issueId: i.id }); await refresh(); });
  return (
    <div className={`remark ${i.severity}`}>
      <p><strong>{REMARKS[i.category] ? tr(REMARKS[i.category]!) : i.category}{currentLang() === "en" ? "." : "："}</strong> <Note text={i.explanation} /></p>
      {i.suggestedRevision && <blockquote><Proposed from={p.translatedText} to={i.suggestedRevision} tokens={p.tokens} /></blockquote>}
      <Problem>{act.error}</Problem>
      {p.translatedText !== null && (
        <div className="row small">
          {i.canAccept && <button disabled={act.busy} onClick={() => void accept()}>{tr("Use this text")}</button>}
          <button disabled={act.busy} onClick={() => void dismiss()}>{tr("It is fine as it is")}</button>
        </div>
      )}
    </div>
  );
}

function CommentForm({ start, submit, close }: { start: string; submit: (body: string) => Promise<unknown>; close: () => void }) {
  const [body, setBody] = useState(start);
  const act = useAction();
  const send = () => act.run(async () => { await submit(body); await refresh(); close(); });
  return (
    <form onSubmit={(e) => { e.preventDefault(); void send(); }}
      onKeyDown={(e) => {
        if (e.key === "Escape") { e.stopPropagation(); close(); }
        if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && body.trim()) { e.preventDefault(); e.stopPropagation(); void send(); }
      }}>
      <label>{tr("What should change?")}<textarea autoFocus rows={2} maxLength={1000} required value={body} onChange={(e) => setBody(e.target.value)} /></label>
      <Problem>{act.error}</Problem>
      <div className="row small"><button className="main" disabled={act.busy}>{tr("Save comment")}</button><button type="button" onClick={close}>{tr("Cancel")}</button></div>
    </form>
  );
}
const AddComment = ({ p, close }: { p: ParagraphView; close: () => void }) =>
  <CommentForm start="" close={close} submit={(body) => call("comment_add", { paragraphId: p.id, category: "other", body })} />;

function Comment({ c, p }: { c: ReviewComment; p: ParagraphView }) {
  const [editing, setEditing] = useState(false);
  const act = useAction();
  const run = (f: () => Promise<unknown>) => act.run(async () => { await f(); await refresh(); });
  if (editing) return <CommentForm start={c.body} close={() => setEditing(false)} submit={(body) => call("comment_update", { id: c.id, body })} />;
  return (
    <div className="remark comment">
      <p><strong>{tr("Your comment")}{currentLang() === "en" ? "." : "："}</strong> {c.body}</p>
      {p.humanEdited && <p className="hint">{tr("You wrote this text yourself, so translating again leaves it alone.")} <button className="link" onClick={() => void run(() => call("paragraph_unlock", { paragraphId: p.id }))}>{tr("Let iveq replace it")}</button></p>}
      <Problem>{act.error}</Problem>
      <div className="row small"><button onClick={() => setEditing(true)}>{tr("Edit comment")}</button><button disabled={act.busy} onClick={() => void run(() => call("comment_delete", { id: c.id }))}>{tr("Delete comment")}</button></div>
    </div>
  );
}

function History({ p, close }: { p: ParagraphView; close: () => void }) {
  const [list, setList] = useState<Awaited<ReturnType<typeof load>> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const act = useAction();
  const load = () => call("paragraph_history", { paragraphId: p.id });
  useEffect(() => { load().then(setList, (e: unknown) => setError(explain(e))); }, [p.revision]);
  const use = (versionId: number) => act.run(async () => { await call("paragraph_restore", { versionId }); await refresh(); close(); });
  const by: Record<TextOrigin, Key> = { llm: "Translated", human: "You", suggestion: "Suggestion you accepted", memory: "Copied", rename: "Name changed" };
  return (
    <div className="versions">
      <Problem>{error ?? act.error}</Problem>
      {list && list.length > 1 && <p className="hint">{tr("Going back to a version removes what is struck out and adds what is underlined.")}</p>}
      {list?.slice(1).map((v) => (
        <div key={v.id}><small>{listed([tr(by[v.origin]), showDate(v.createdAt)])}</small><p><Proposed from={p.translatedText?.replace(TOKEN, "") ?? null} to={v.text} tokens={[]} /></p><button disabled={act.busy} onClick={() => void use(v.id)}>{tr("Use this version")}</button></div>
      ))}
      <button onClick={close}>{tr("Close")}</button>
    </div>
  );
}
