import { fromApp, joined, tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { ChineseQuotes, ExportCheck, SourceLang } from "../bindings";
import { call } from "../ipc/client";
import { client, explain } from "../lib/state";
import { useTarget } from "../lib/target";
import { Drawer, Problem, useAction } from "./basics";

/** `editor` opens a passage; it is given when every part needs approval. */
export function Export({ source, close, editor }: { source: SourceLang; close: () => void; editor?: (chapter: string) => void }) {
  const check = useQuery({ queryKey: ["export"], queryFn: () => call("export_check", {}), staleTime: 0, gcTime: 0 });
  const [path, setPath] = useState<string | null>(null);
  const chinese = useTarget() === "zh-Hans";
  // Novels from Japan usually keep corner brackets in Chinese.
  const [quotes, setQuotes] = useState<ChineseQuotes>(source === "ja" ? "corner" : "curly");
  const act = useAction();
  const save = (draft: boolean) => act.run(async () => {
    const p = await call("export_run", { options: { allowDraft: draft, acceptAsReader: !draft && !editor, layoutOverride: true, chineseQuotes: chinese ? quotes : null } });
    if (p) { setPath(p); await client.invalidateQueries({ queryKey: ["book"] }); }
  });
  const add = useAction();
  const addReadings = () => add.run(async () => { await call("readings_add", {}); await Promise.all(["export", "rows"].map((k) => client.invalidateQueries({ queryKey: [k] }))); });
  const c = check.data;
  return (
    <Drawer title={tr("Save as EPUB")} onClose={close}>
      <Problem>{check.error && explain(check.error)}</Problem>
      {path ? <>
        <p className="good" role="status">{tr("Saved to {path}", { path })}</p>
        <div className="row"><button className="main" onClick={() => void call("export_reveal", {})}>{tr("Show in folder")}</button><button onClick={close}>{tr("Close")}</button></div>
      </> : c && <>{chinese && <fieldset>
        <legend>{tr("Quotation marks")}</legend>
        {(["corner", "curly"] as const).map((q) => (
          <label className="tick" key={q}><input type="radio" name="quotes" checked={quotes === q} onChange={() => setQuotes(q)} /><span lang="zh-Hans">{q === "corner" ? "「你好」" : "“你好”"}</span></label>
        ))}
      </fieldset>}{c.readings > 0 && <div className="note">
        <p>{joined([tr("{n} passage has words that the original prints with a second reading, such as a game term.|{n} passages have words that the original prints with a second reading, such as a game term.", { n: c.readings }), tr("iveq can add those that matter to the book.")])}</p>
        <Problem>{add.error}</Problem>
        <button disabled={add.busy || act.busy} onClick={() => void addReadings()}>{add.busy ? tr("Adding readings…") : tr("Add readings")}</button>
      </div>}{editor && c.blockers.length > 0 ? <Waiting c={c} open={editor} busy={act.busy} error={act.error} save={() => void save(true)} /> : c.blockers.length > 0 ? <>
        <p>{joined([tr("{n} part of this book is not translated yet.|{n} parts of this book are not translated yet.", { n: c.blockers.length }), tr("You can save an unfinished draft. Those parts stay in the original language.")])}</p>
        <Problem>{act.error}</Problem>
        <button className="main" disabled={act.busy} onClick={() => void save(true)}>{tr("Save a draft")}</button>
      </> : <>
        <p>{joined([editor ? tr("Every part is approved.") : tr("The whole book is translated."), tr("The file works in e-readers and reading apps.")])}</p>
        {c.warnings.length > 0 && <p className="note">{joined([tr("The glossary changed after {n} part was translated.|The glossary changed after {n} parts were translated.", { n: c.warnings.length }), tr("You can save anyway.")])}</p>}
        {c.uncertain > 0 && <p className="note">{joined([tr("{n} passage is still uncertain.|{n} passages are still uncertain.", { n: c.uncertain }), tr("You can save anyway.")])}</p>}
        <p className="hint">{tr("This is a machine translation, so some mistakes may have gone unnoticed.")}</p>
        <Problem>{act.error}</Problem>
        <button className="main" disabled={act.busy} onClick={() => void save(false)}>{act.busy ? tr("Saving…") : c.uncertain > 0 ? tr("Save with {n} uncertain passage|Save with {n} uncertain passages", { n: c.uncertain }) : tr("Save the book")}</button>
      </>}</>}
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
    <p>{tr("{n} part is not ready. Approve it first, or save a draft.|{n} parts are not ready. Approve them first, or save a draft.", { n: c.blockers.length })}</p>
    <ul className="plain">{list.slice(0, 30).map(([id, x]) => (
      <li key={id}><button className="card" onClick={() => open(id)}><strong>{id === "ch00" ? tr("Titles and contents") : tr("Chapter {n}", { n: Number(id.slice(2)) })}</strong><small>{joined([tr("{n} part.|{n} parts.", { n: x.n }), ...[...x.why].map(fromApp)])}</small></button></li>
    ))}</ul>
    {list.length > 30 && <p className="hint">{joined([tr("And {n} more chapter.|And {n} more chapters.", { n: list.length - 30 }), tr("The list of chapters can show only those that are not approved.")])}</p>}
    <label className="tick"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} /><span>{tr("Save a draft anyway. Its title will say that it is a draft, and untranslated parts stay in the original language.")}</span></label>
    <Problem>{error}</Problem>
    <button disabled={busy || !sure} onClick={save}>{tr("Save a draft")}</button>
  </>;
}
