import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { ExportCheck } from "../bindings";
import { call } from "../ipc/client";
import { client, count, explain } from "../lib/state";
import { Drawer, Problem, useAction } from "./basics";

/** `editor` opens a passage; it is given when every part needs approval. */
export function Export({ close, editor }: { close: () => void; editor?: (chapter: string) => void }) {
  const check = useQuery({ queryKey: ["export"], queryFn: () => call("export_check", {}), staleTime: 0, gcTime: 0 });
  const [path, setPath] = useState<string | null>(null);
  const act = useAction();
  const save = (draft: boolean) => act.run(async () => {
    const p = await call("export_run", { options: { allowDraft: draft, acceptAsReader: !draft && !editor, layoutOverride: true } });
    if (p) { setPath(p); await client.invalidateQueries({ queryKey: ["book"] }); }
  });
  const c = check.data;
  return (
    <Drawer title="Save as EPUB" onClose={close}>
      <Problem>{check.error && explain(check.error)}</Problem>
      {path ? <>
        <p className="good" role="status">Saved to {path}</p>
        <div className="row"><button className="main" onClick={() => void call("export_reveal", {})}>Show in folder</button><button onClick={close}>Close</button></div>
      </> : c && (editor && c.blockers.length > 0 ? <Waiting c={c} open={editor} busy={act.busy} error={act.error} save={() => void save(true)} /> : c.blockers.length > 0 ? <>
        <p>{count(c.blockers.length, "part")} of this book {c.blockers.length === 1 ? "is" : "are"} not translated yet. You can save an unfinished draft. Those parts stay in the original language.</p>
        <Problem>{act.error}</Problem>
        <button className="main" disabled={act.busy} onClick={() => void save(true)}>Save a draft</button>
      </> : <>
        <p>{editor ? "Every part is approved." : "The whole book is translated."} The file works in e-readers and reading apps.</p>
        {c.warnings.length > 0 && <p className="note">The glossary changed after {count(c.warnings.length, "part was", "parts were")} translated. You can save anyway.</p>}
        {c.uncertain > 0 && <p className="note">{count(c.uncertain, "passage is", "passages are")} still uncertain. You can save anyway.</p>}
        <p className="hint">This is a machine translation, so some mistakes may have gone unnoticed.</p>
        <Problem>{act.error}</Problem>
        <button className="main" disabled={act.busy} onClick={() => void save(false)}>{act.busy ? "Saving…" : c.uncertain > 0 ? `Save with ${count(c.uncertain, "uncertain passage")}` : "Save the book"}</button>
      </>)}
    </Drawer>
  );
}

function Waiting({ c, open, busy, error, save }: { c: ExportCheck; open: (chapter: string) => void; busy: boolean; error: string | null; save: () => void }) {
  const [sure, setSure] = useState(false);
  const chapters = new Map<string, { n: number; why: Set<string> }>();
  for (const b of c.blockers) {
    const id = b.chunkId?.split("_")[0] ?? "";
    const x = chapters.get(id) ?? { n: 0, why: new Set<string>() };
    x.n += 1;
    x.why.add(b.message);
    chapters.set(id, x);
  }
  const list = [...chapters];
  return <>
    <p>{count(c.blockers.length, "part is", "parts are")} not ready. Approve {c.blockers.length === 1 ? "it" : "them"} first, or save a draft.</p>
    <ul className="plain">{list.slice(0, 30).map(([id, x]) => (
      <li key={id}><button className="card" onClick={() => open(id)}><strong>{id === "ch00" ? "Titles and contents" : `Chapter ${Number(id.slice(2))}`}</strong><small>{count(x.n, "part")}. {[...x.why].join(" ")}</small></button></li>
    ))}</ul>
    {list.length > 30 && <p className="hint">And {count(list.length - 30, "more chapter")}. The list of chapters can show only those that are not approved.</p>}
    <label className="tick"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} /><span>Save a draft anyway. Its title will say that it is a draft, and untranslated parts stay in the original language.</span></label>
    <Problem>{error}</Problem>
    <button disabled={busy || !sure} onClick={save}>Save a draft</button>
  </>;
}
