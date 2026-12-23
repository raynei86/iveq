import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { AddedChapter, AddPreview, DiffPiece } from "../bindings";
import { call } from "../ipc/client";
import { client, count, explain } from "../lib/state";
import { Drawer, Problem, useAction } from "./basics";

const name = (c: AddedChapter) => c.title || "Untitled section";

/** The button, and the check before anything is added. */
export function AddChapters() {
  const act = useAction();
  const [preview, setPreview] = useState<AddPreview | null>(null);
  return <>
    <button className="add" disabled={act.busy} onClick={() => void act.run(async () => setPreview(await call("chapters_pick", {})))}>{act.busy ? "Reading…" : "Add chapters"}</button>
    <Problem>{act.error}</Problem>
    {preview && <Review key={preview.previewId} p={preview} close={() => setPreview(null)} />}
  </>;
}

function Review({ p, close }: { p: AddPreview; close: () => void }) {
  const of = (s: AddedChapter["state"]) => p.chapters.filter((c) => c.state === s);
  const fresh = of("new"), same = of("same"), changed = of("changed"), unplaced = of("unplaced");
  const [skip, setSkip] = useState<ReadonlySet<number>>(new Set());
  const act = useAction();
  const toggle = (n: number) => setSkip((s) => { const t = new Set(s); if (!t.delete(n)) t.add(n); return t; });
  const chosen = fresh.filter((c) => !skip.has(c.index)).map((c) => c.index);
  const add = () => act.run(async () => {
    await call("chapters_add", { previewId: p.previewId, indexes: chosen });
    await client.invalidateQueries();
    close();
  });
  return (
    <Drawer wide title="Add chapters" onClose={close}>
      {p.warnings.map((w) => <p className="note" key={w}>{w}</p>)}
      {fresh.length === 0 ? <p>This file has no new chapters for the end of your book.</p> : (
        <fieldset>
          <legend>{count(fresh.length, "new chapter")}</legend>
          {p.lastChapter && <p className="hint">Your book ends with “{p.lastChapter}”. These come after it. Untick anything you don't need.</p>}
          <ol className="chapters">
            {fresh.map((c) => (
              <li key={c.index}><label>
                <input type="checkbox" checked={!skip.has(c.index)} onChange={() => toggle(c.index)} />
                <span>{name(c)}</span>
                <small>{count(c.characters, "character")}</small>
              </label></li>
            ))}
          </ol>
        </fieldset>
      )}
      {same.length > 0 && <p>{count(same.length, "chapter is", "chapters are")} already in your book.</p>}
      {unplaced.length > 0 && <p className="note">iveq can only add chapters at the end, so it leaves out {unplaced.map((c) => `“${name(c)}”`).join(", ")}.</p>}
      {changed.length > 0 && (
        <section className="changes">
          <h3>{count(changed.length, "chapter is", "chapters are")} different in this file</h3>
          <p className="hint">Your version is kept. Open a chapter to compare the original text.</p>
          {changed.map((c) => <Changed key={c.index} preview={p.previewId} c={c} />)}
        </section>
      )}
      <Problem>{act.error}</Problem>
      <div className="row">
        {fresh.length > 0 && <button className="main" disabled={act.busy || chosen.length === 0} onClick={() => void add()}>{act.busy ? "Adding…" : `Add ${count(chosen.length, "chapter")}`}</button>}
        <button onClick={close}>{fresh.length > 0 ? "Cancel" : "Close"}</button>
      </div>
    </Drawer>
  );
}

function Changed({ preview, c }: { preview: string; c: AddedChapter }) {
  const [open, setOpen] = useState(false);
  const q = useQuery({ queryKey: ["diff", preview, c.index], enabled: open, queryFn: () => call("chapters_diff", { previewId: preview, index: c.index }) });
  return (
    <details onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{name(c)}</summary>
      <Problem>{q.error && explain(q.error)}</Problem>
      {q.data && (
        <div className="diff">
          <b>Your book</b><b>New file</b>
          {q.data.map((r, i) => r.same > 0
            ? <p className="hint" key={i}>{count(r.same, "paragraph is", "paragraphs are")} the same</p>
            : [<Side key={`${i}o`} of={r.old} gone />, <Side key={`${i}n`} of={r.new} />])}
        </div>
      )}
    </details>
  );
}

const Side = ({ of, gone }: { of: DiffPiece[] | null; gone?: boolean }) => (
  <p className={gone ? "old" : "new"}>
    {of ? of.map((x, i) => !x.changed ? x.text : gone ? <del key={i}>{x.text}</del> : <ins key={i}>{x.text}</ins>)
      : <span className="hint">{gone ? "Not in your book" : "Not in the new file"}</span>}
  </p>
);
