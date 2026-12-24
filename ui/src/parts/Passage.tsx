import { type Key, joined, tr } from "../lib/i18n";
import { Fragment, useState } from "react";
import type { NameChoice, NoteCategory, NoteOutcome, ReaderParagraph, RenamePreview } from "../bindings";
import { call } from "../ipc/client";
import { client } from "../lib/state";
import { Problem, useAction } from "./basics";

const REASONS: { id: NoteCategory; text: Key }[] = [
  { id: "wrong_name", text: "A name is wrong" },
  { id: "wrong_speaker", text: "The wrong person speaks or acts" },
  { id: "confusing", text: "It is confusing" },
  { id: "too_stiff", text: "It sounds stiff" },
  { id: "other", text: "Something else" },
];

interface Mark { on: boolean; toggle: () => void }

export function Passage({ p, selected, select, mark }: { p: ReaderParagraph; selected: boolean; select: () => void; mark: Mark }) {
  const Tag = p.kind === "heading" ? "h2" : "p";
  const [open, setOpen] = useState<number | null>(null);
  const note = p.parts.find((x) => x.note && x.note.number === open)?.note;
  return (
    <div id={p.id} className={`passage ${p.kind}${selected ? " selected" : ""}${mark.on ? " marked" : ""}`}>
      <Tag>{mark.on && <span className="sr">{tr("Bookmarked")}: </span>}{p.uncertain && <span className="unsure" title={tr("iveq is not sure about this passage")}><span className="sr">{tr("Uncertain: ")}</span></span>}{p.parts.length === 0 ? p.text : p.parts.map((x, i) => (
        <Fragment key={i}>{x.reading ? <ruby>{x.text}<rp>（</rp><rt>{x.reading}</rt><rp>）</rp></ruby> : x.text}{x.note && <Ref n={x.note.number} open={open === x.note.number} toggle={() => setOpen((o) => (o === x.note!.number ? null : x.note!.number))} />}</Fragment>
      ))}</Tag>
      {note && <div className="foot" role="note"><span><b>{note.words}</b> {note.body}</span><button className="quiet" onClick={() => setOpen(null)}>{tr("Close")}</button></div>}
      <button className="handle" aria-expanded={selected} aria-label={tr("Original and corrections")} title={tr("Original and corrections")} onClick={select}>⋯</button>
      {selected && <Details p={p} mark={mark} close={select} />}
    </div>
  );
}

/** The number of a footnote. The note opens below the passage. */
function Ref({ n, open, toggle }: { n: number; open: boolean; toggle: () => void }) {
  return <sup className="ref"><button aria-expanded={open} aria-label={tr("Footnote {n}", { n })} onClick={toggle}>{n}</button></sup>;
}

function Details({ p, mark, close }: { p: ReaderParagraph; mark: Mark; close: () => void }) {
  const [noting, setNoting] = useState(false);
  return (
    <aside>
      <blockquote>{p.source}</blockquote>
      {noting ? <Note p={p} close={close} /> : (
        <div className="row"><button className="main" onClick={() => setNoting(true)}>{tr("Something's off")}</button><button onClick={mark.toggle}>{mark.on ? tr("Remove bookmark") : tr("Bookmark")}</button><button onClick={close}>{tr("Close")}</button></div>
      )}
    </aside>
  );
}

function Note({ p, close }: { p: ReaderParagraph; close: () => void }) {
  const [reason, setReason] = useState<NoteCategory | null>(null);
  const [body, setBody] = useState("");
  const [result, setResult] = useState<NoteOutcome | null>(null);
  const act = useAction();
  const send = (unlock = false) => act.run(async () => {
    if (unlock) await call("paragraph_unlock", { paragraphId: p.id });
    const r = await call("reader_note", { paragraphId: p.id, category: reason!, body: body || null });
    setResult(r);
    if (r.fix === "retranslated") await client.invalidateQueries({ queryKey: ["chapter"] });
  });
  if (result?.fix === "rename") return <PickName choices={result.candidates} close={close} />;
  if (result?.fix === "needs_unlock") {
    return <><p>{tr("You chose this version yourself. Replace it with a new translation?")}</p>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy} onClick={() => void send(true)}>{act.busy ? tr("Translating again…") : tr("Replace it")}</button><button onClick={close}>{tr("Keep mine")}</button></div></>;
  }
  if (result?.fix === "retranslated") return <Redone result={result} close={close} />;
  return (
    <form onSubmit={(e) => { e.preventDefault(); void send(); }}>
      <fieldset disabled={act.busy}>
        <legend>{tr("What is wrong?")}</legend>
        {REASONS.map((r) => (
          <label className="tick" key={r.id}><input type="radio" name="reason" required checked={reason === r.id} onChange={() => setReason(r.id)} /><span>{tr(r.text)}</span></label>
        ))}
        {reason && reason !== "wrong_name" && (
          <label>{reason === "other" ? tr("What should change?") : <>{tr("Anything to add?")} <span className="hint">{tr("optional")}</span></>}
            <textarea rows={2} maxLength={1000} value={body} onChange={(e) => setBody(e.target.value)} required={reason === "other"} /></label>
        )}
      </fieldset>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy || !reason}>{act.busy ? tr("Translating again…") : reason === "wrong_name" ? tr("Next") : tr("Translate it again")}</button><button type="button" onClick={close}>{tr("Cancel")}</button></div>
    </form>
  );
}

function Redone({ result, close }: { result: Extract<NoteOutcome, { fix: "retranslated" }>; close: () => void }) {
  const act = useAction();
  if (!result.changed) return <><p>{tr("iveq could not make a better version. The text is unchanged.")}</p><button onClick={close}>{tr("Close")}</button></>;
  const restore = () => act.run(async () => {
    await call("paragraph_restore", { versionId: result.previousVersion! });
    await client.invalidateQueries({ queryKey: ["chapter"] });
    close();
  });
  return (
    <>
      <p role="status">{tr("This passage has been translated again. The new text is shown above.")}</p>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" onClick={close}>{tr("Keep it")}</button>{result.previousVersion !== null && <button disabled={act.busy} onClick={() => void restore()}>{tr("Go back to the old version")}</button>}</div>
    </>
  );
}

function PickName({ choices, close }: { choices: NameChoice[]; close: () => void }) {
  const [entry, setEntry] = useState<string | null>(choices[0]?.entryId ?? null);
  const [other, setOther] = useState("");
  const [to, setTo] = useState("");
  const [preview, setPreview] = useState<RenamePreview | null>(null);
  const act = useAction();
  const known = choices.find((c) => c.entryId === entry);
  const look = () => act.run(async () => setPreview(await call("rename_preview", { entryId: entry, from: known?.current ?? other, to })));
  if (preview) return <ConfirmRename preview={preview} close={close} cancel={() => setPreview(null)} />;
  return (
    <form onSubmit={(e) => { e.preventDefault(); void look(); }}>
      <fieldset>
        <legend>{tr("Which name?")}</legend>
        {choices.map((c) => <label className="tick" key={c.entryId}><input type="radio" name="name" checked={entry === c.entryId} onChange={() => setEntry(c.entryId)} /><span>{c.current} <small>{c.source}</small></span></label>)}
        {choices.length > 0 && <label className="tick"><input type="radio" name="name" checked={entry === null} onChange={() => setEntry(null)} /><span>{tr("Another name")}</span></label>}
        {entry === null && <label>{tr("As it is written now")}<input value={other} onChange={(e) => setOther(e.target.value)} required /></label>}
      </fieldset>
      <label>{tr("It should be")}<input value={to} onChange={(e) => setTo(e.target.value)} required /></label>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy}>{tr("Find it in the book")}</button><button type="button" onClick={close}>{tr("Cancel")}</button></div>
    </form>
  );
}

export function ConfirmRename({ preview: p, close, cancel }: { preview: RenamePreview; close: () => void; cancel: () => void }) {
  const act = useAction();
  const [undo, setUndo] = useState<string | null>(null);
  const refresh = () => Promise.all(["chapter", "book", "questions"].map((k) => client.invalidateQueries({ queryKey: [k] })));
  const apply = () => act.run(async () => { setUndo(await call("rename_apply", { previewId: p.previewId })); await refresh(); });
  const revert = () => act.run(async () => { await call("rename_undo", { renameId: undo! }); await refresh(); close(); });
  if (undo) {
    return <><p className="good" role="status">{tr("Changed “{from}” to “{to}” in {n} passage.|Changed “{from}” to “{to}” in {n} passages.", { from: p.from, to: p.to, n: p.matches.length })}</p><Problem>{act.error}</Problem>
      <div className="row"><button className="main" onClick={close}>{tr("Done")}</button><button disabled={act.busy} onClick={() => void revert()}>{tr("Undo")}</button></div></>;
  }
  if (p.matches.length === 0) return <><p>{tr("“{from}” does not appear in the translated text.", { from: p.from })}</p><button onClick={cancel}>{tr("Back")}</button></>;
  return (
    <>
      <p>{joined([
        tr("Change “{from}” to “{to}” in {n} passage?|Change “{from}” to “{to}” in {n} passages?", { from: p.from, to: p.to, n: p.matches.length }),
        p.lockedSkipped > 0 && tr("{n} passage you changed yourself will be left alone.|{n} passages you changed yourself will be left alone.", { n: p.lockedSkipped }),
      ])}</p>
      <ul className="samples">{p.matches.slice(0, 3).map((m) => <li key={m.paragraphId}>{around(m.after, p.to)}</li>)}</ul>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy} onClick={() => void apply()}>{tr("Change all")}</button><button onClick={cancel}>{tr("Back")}</button></div>
    </>
  );
}

function around(text: string, name: string) {
  const i = text.indexOf(name);
  const [a, b] = [Math.max(0, i - 40), Math.min(text.length, i + name.length + 40)];
  return <>{a > 0 && "…"}{text.slice(a, i)}<mark>{name}</mark>{text.slice(i + name.length, b)}{b < text.length && "…"}</>;
}
