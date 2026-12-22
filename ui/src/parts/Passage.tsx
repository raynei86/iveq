import { useState } from "react";
import type { NameChoice, NoteCategory, NoteOutcome, ReaderParagraph, RenamePreview } from "../bindings";
import { call } from "../ipc/client";
import { client, count } from "../lib/state";
import { Problem, useAction } from "./basics";

const REASONS: { id: NoteCategory; text: string }[] = [
  { id: "wrong_name", text: "A name is wrong" },
  { id: "wrong_speaker", text: "The wrong person speaks or acts" },
  { id: "confusing", text: "It is confusing" },
  { id: "too_stiff", text: "It sounds stiff" },
  { id: "other", text: "Something else" },
];

export function Passage({ p, selected, select }: { p: ReaderParagraph; selected: boolean; select: () => void }) {
  const Tag = p.kind === "heading" ? "h2" : "p";
  return (
    <div id={p.id} className={`passage ${p.kind}${selected ? " selected" : ""}`}>
      <Tag>{p.uncertain && <span className="unsure" title="iveq is not sure about this passage"><span className="sr">Uncertain: </span></span>}{p.text}</Tag>
      <button className="handle" aria-expanded={selected} aria-label="Original and corrections" title="Original and corrections" onClick={select}>⋯</button>
      {selected && <Details p={p} close={select} />}
    </div>
  );
}

function Details({ p, close }: { p: ReaderParagraph; close: () => void }) {
  const [noting, setNoting] = useState(false);
  return (
    <aside>
      <blockquote>{p.source}</blockquote>
      {noting ? <Note p={p} close={close} /> : (
        <div className="row"><button className="main" onClick={() => setNoting(true)}>Something's off</button><button onClick={close}>Close</button></div>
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
    return <><p>You chose this version yourself. Replace it with a new translation?</p>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy} onClick={() => void send(true)}>{act.busy ? "Translating again…" : "Replace it"}</button><button onClick={close}>Keep mine</button></div></>;
  }
  if (result?.fix === "retranslated") return <Redone result={result} close={close} />;
  return (
    <form onSubmit={(e) => { e.preventDefault(); void send(); }}>
      <fieldset disabled={act.busy}>
        <legend>What is wrong?</legend>
        {REASONS.map((r) => (
          <label className="tick" key={r.id}><input type="radio" name="reason" required checked={reason === r.id} onChange={() => setReason(r.id)} /><span>{r.text}</span></label>
        ))}
        {reason && reason !== "wrong_name" && (
          <label>{reason === "other" ? "What should change?" : <>Anything to add? <span className="hint">optional</span></>}
            <textarea rows={2} maxLength={1000} value={body} onChange={(e) => setBody(e.target.value)} required={reason === "other"} /></label>
        )}
      </fieldset>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy || !reason}>{act.busy ? "Translating again…" : reason === "wrong_name" ? "Next" : "Translate it again"}</button><button type="button" onClick={close}>Cancel</button></div>
    </form>
  );
}

function Redone({ result, close }: { result: Extract<NoteOutcome, { fix: "retranslated" }>; close: () => void }) {
  const act = useAction();
  const [toneSet, setToneSet] = useState(false);
  if (!result.changed) return <><p>iveq could not make a better version. The text is unchanged.</p><button onClick={close}>Close</button></>;
  const restore = () => act.run(async () => {
    await call("paragraph_restore", { versionId: result.previousVersion! });
    await client.invalidateQueries({ queryKey: ["chapter"] });
    close();
  });
  const loosen = () => act.run(async () => {
    const brief = await call("style_brief_get", {});
    await call("style_brief_set", { brief: { ...brief, tone: `${brief.tone} Readers found earlier chapters stiff: use contractions and natural, relaxed phrasing.` } });
    setToneSet(true);
  });
  return (
    <>
      <p role="status">This passage has been translated again. The new text is shown above.</p>
      {result.suggestTone && (toneSet ? <p className="good">Chapters from now on will sound more relaxed.</p>
        : <p>Several passages felt stiff to you. <button className="link" onClick={() => void loosen()}>Make the remaining chapters more relaxed</button></p>)}
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" onClick={close}>Keep it</button>{result.previousVersion !== null && <button disabled={act.busy} onClick={() => void restore()}>Go back to the old version</button>}</div>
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
        <legend>Which name?</legend>
        {choices.map((c) => <label className="tick" key={c.entryId}><input type="radio" name="name" checked={entry === c.entryId} onChange={() => setEntry(c.entryId)} /><span>{c.current} <small>{c.source}</small></span></label>)}
        {choices.length > 0 && <label className="tick"><input type="radio" name="name" checked={entry === null} onChange={() => setEntry(null)} /><span>Another name</span></label>}
        {entry === null && <label>As it is written now<input value={other} onChange={(e) => setOther(e.target.value)} required /></label>}
      </fieldset>
      <label>It should be<input value={to} onChange={(e) => setTo(e.target.value)} required /></label>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy}>Find it in the book</button><button type="button" onClick={close}>Cancel</button></div>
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
    return <><p className="good" role="status">Changed “{p.from}” to “{p.to}” in {count(p.matches.length, "passage")}.</p><Problem>{act.error}</Problem>
      <div className="row"><button className="main" onClick={close}>Done</button><button disabled={act.busy} onClick={() => void revert()}>Undo</button></div></>;
  }
  if (p.matches.length === 0) return <><p>“{p.from}” does not appear in the translated text.</p><button onClick={cancel}>Back</button></>;
  return (
    <>
      <p>Change “{p.from}” to “{p.to}” in {count(p.matches.length, "passage")}?{p.lockedSkipped > 0 && ` ${count(p.lockedSkipped, "passage")} you changed yourself will be left alone.`}</p>
      <ul className="samples">{p.matches.slice(0, 3).map((m) => <li key={m.paragraphId}>{around(m.after, p.to)}</li>)}</ul>
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy} onClick={() => void apply()}>Change all</button><button onClick={cancel}>Back</button></div>
    </>
  );
}

function around(text: string, name: string) {
  const i = text.indexOf(name);
  const [a, b] = [Math.max(0, i - 40), Math.min(text.length, i + name.length + 40)];
  return <>{a > 0 && "…"}{text.slice(a, i)}<mark>{name}</mark>{text.slice(i + name.length, b)}{b < text.length && "…"}</>;
}
