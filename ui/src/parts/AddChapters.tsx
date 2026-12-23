import { fromApp, listed, tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { AddedChapter, AddPreview, DiffPiece } from "../bindings";
import { call } from "../ipc/client";
import { client, explain } from "../lib/state";
import { Drawer, Problem, useAction } from "./basics";

const name = (c: AddedChapter) => c.title || tr("Untitled section");

/** The button, and the check before anything is added. */
export function AddChapters() {
  const act = useAction();
  const [preview, setPreview] = useState<AddPreview | null>(null);
  return <>
    <button className="add" disabled={act.busy} onClick={() => void act.run(async () => setPreview(await call("chapters_pick", {})))}>{act.busy ? tr("Reading…") : tr("Add chapters")}</button>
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
    <Drawer wide title={tr("Add chapters")} onClose={close}>
      {p.warnings.map((w) => <p className="note" key={w}>{fromApp(w)}</p>)}
      {fresh.length === 0 ? <p>{tr("This file has no new chapters for the end of your book.")}</p> : (
        <fieldset>
          <legend>{tr("{n} new chapter|{n} new chapters", { n: fresh.length })}</legend>
          {p.lastChapter && <p className="hint">{tr("Your book ends with “{title}”. These come after it. Untick anything you don't need.", { title: p.lastChapter })}</p>}
          <ol className="chapters">
            {fresh.map((c) => (
              <li key={c.index}><label>
                <input type="checkbox" checked={!skip.has(c.index)} onChange={() => toggle(c.index)} />
                <span>{name(c)}</span>
                <small>{tr("{n} character|{n} characters", { n: c.characters })}</small>
              </label></li>
            ))}
          </ol>
        </fieldset>
      )}
      {same.length > 0 && <p>{tr("{n} chapter is already in your book.|{n} chapters are already in your book.", { n: same.length })}</p>}
      {unplaced.length > 0 && <p className="note">{tr("iveq can only add chapters at the end, so it leaves out {titles}.", { titles: listed(unplaced.map((c) => tr("“{title}”", { title: name(c) }))) })}</p>}
      {changed.length > 0 && (
        <section className="changes">
          <h3>{tr("{n} chapter is different in this file|{n} chapters are different in this file", { n: changed.length })}</h3>
          <p className="hint">{tr("Your version is kept. Open a chapter to compare the original text.")}</p>
          {changed.map((c) => <Changed key={c.index} preview={p.previewId} c={c} />)}
        </section>
      )}
      <Problem>{act.error}</Problem>
      <div className="row">
        {fresh.length > 0 && <button className="main" disabled={act.busy || chosen.length === 0} onClick={() => void add()}>{act.busy ? tr("Adding…") : tr("Add {n} chapter|Add {n} chapters", { n: chosen.length })}</button>}
        <button onClick={close}>{fresh.length > 0 ? tr("Cancel") : tr("Close")}</button>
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
          <b>{tr("Your book")}</b><b>{tr("New file")}</b>
          {q.data.map((r, i) => r.same > 0
            ? <p className="hint" key={i}>{tr("{n} paragraph is the same|{n} paragraphs are the same", { n: r.same })}</p>
            : [<Side key={`${i}o`} of={r.old} gone />, <Side key={`${i}n`} of={r.new} />])}
        </div>
      )}
    </details>
  );
}

const Side = ({ of, gone }: { of: DiffPiece[] | null; gone?: boolean }) => (
  <p className={gone ? "old" : "new"}>
    {of ? of.map((x, i) => !x.changed ? x.text : gone ? <del key={i}>{x.text}</del> : <ins key={i}>{x.text}</ins>)
      : <span className="hint">{gone ? tr("Not in your book") : tr("Not in the new file")}</span>}
  </p>
);
