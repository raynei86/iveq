import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { LoreEntry, LoreImportPreview, LoreStatus, LoreType, MatchMode, RenamePreview } from "../bindings";
import { call } from "../ipc/client";
import { client, count, explain } from "../lib/state";
import { Drawer, Problem, useAction } from "../parts/basics";
import { ConfirmRename } from "../parts/Passage";

const TYPES: Record<LoreType, string> = { character: "Character", location: "Place", organization: "Group", item: "Object", term: "Term", style_rule: "Style rule" };
const MATCH: Record<MatchMode, string> = { auto: "Automatically", exact: "Anywhere, even inside words", word: "Only as a whole word", always: "In every part of the book" };
const STATUS: Record<LoreStatus, string> = { pending_review: "To review", approved: "Approved", rejected: "Rejected" };
const PAGE = 100;
const changed = () => Promise.all(["terms", "tree", "book", "questions", "rows"].map((k) => client.invalidateQueries({ queryKey: [k] })));
const NEW: LoreEntry = {
  id: "", type: "character", sourceTerm: "", targetTerm: null, aliases: [], pronouns: null, speechStyle: null, notes: null,
  matchMode: "auto", status: "approved", supersedesId: null, origin: "human", evidenceParagraphId: null, revision: 0,
};

interface Props { book: string; pending: number; close: () => void; show: (chapter: string, paragraph?: string) => void; retry: (ids: string[]) => void }

export function Glossary({ book, pending, close, show, retry }: Props) {
  const [status, setStatus] = useState<LoreStatus | null>(pending > 0 ? "pending_review" : null);
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [editing, setEditing] = useState<LoreEntry | null>(null);
  const [incoming, setIncoming] = useState<LoreImportPreview | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const act = useAction();
  const list = useQuery({
    queryKey: ["terms", book, status, query, page], placeholderData: keepPreviousData,
    queryFn: () => call("lore_list", { filter: { status, entryType: null, query: query || null, page } }),
  });
  const entries = list.data?.entries ?? [];
  const total = list.data?.total ?? 0;
  const waiting = entries.filter((e) => e.status === "pending_review").map((e) => e.id);
  const review = (ids: string[], decision: "approve" | "reject") => act.run(async () => { await call("lore_review", { ids, decision }); setPage(0); await changed(); });
  const save = () => act.run(async () => { const path = await call("lore_export", {}); if (path) setSaid(`Saved to ${path}`); });
  const load = () => act.run(async () => setIncoming(await call("lore_import", {})));
  if (editing) {
    return <Drawer wide title={editing.id ? "Edit term" : "Add a term"} onClose={close}>
      <Entry start={editing} retry={(ids) => { retry(ids); close(); }} done={() => { setEditing(null); void changed(); }} />
    </Drawer>;
  }
  if (incoming) {
    return <Drawer wide title="Import a glossary" onClose={close}><Incoming p={incoming} done={() => { setIncoming(null); setStatus(null); void changed(); }} /></Drawer>;
  }
  return (
    <Drawer wide title="Glossary" onClose={close}>
      <p className="hint">Approved terms are used in every translation from now on. Terms still to review are only suggestions to the model.</p>
      <div className="row">
        <input type="search" aria-label="Search terms" placeholder="Search" value={query} onChange={(e) => { setQuery(e.target.value); setPage(0); }} />
        <select aria-label="Show" value={status ?? ""} onChange={(e) => { setStatus((e.target.value || null) as LoreStatus | null); setPage(0); }}>
          <option value="">All terms</option>
          {(Object.keys(STATUS) as LoreStatus[]).map((s) => <option key={s} value={s}>{STATUS[s]}</option>)}
        </select>
      </div>
      <div className="row">
        <button className="main" onClick={() => setEditing(NEW)}>Add a term</button>
        <button disabled={act.busy} onClick={() => void load()}>Import</button>
        <button disabled={act.busy} onClick={() => void save()}>Export</button>
        {waiting.length > 1 && <button disabled={act.busy} onClick={() => void review(waiting, "approve")}>Approve these {waiting.length}</button>}
      </div>
      {said && <p className="good" role="status">{said}</p>}
      <Problem>{act.error ?? (list.error && explain(list.error))}</Problem>
      {list.data && entries.length === 0 && <p>{query || status ? "No terms match." : "No terms yet. iveq collects names as it translates."}</p>}
      <ul className="terms">
        {entries.map((e) => (
          <li key={e.id}>
            <div>
              <strong>{e.targetTerm ?? "(no translation yet)"}</strong> <span lang="und">{e.sourceTerm}</span>
              <small>{[TYPES[e.type], e.pronouns, e.speechStyle, e.supersedesId && "Suggested change to an approved term", e.status !== "approved" && STATUS[e.status]].filter(Boolean).join(", ")}</small>
              {e.notes && <small>{e.notes}</small>}
            </div>
            <div className="row small">
              {e.status !== "approved" && <button className="main" disabled={act.busy} onClick={() => void review([e.id], "approve")}>Approve</button>}
              {e.status === "pending_review" && <button disabled={act.busy} onClick={() => void review([e.id], "reject")}>Reject</button>}
              {!e.supersedesId && <button onClick={() => setEditing(e)}>Edit</button>}
              {e.evidenceParagraphId && <button onClick={() => show(e.evidenceParagraphId!.split("_")[0]!, e.evidenceParagraphId!)}>See in the text</button>}
            </div>
          </li>
        ))}
      </ul>
      {total > PAGE && (
        <div className="row"><button disabled={page === 0} onClick={() => setPage(page - 1)}>Back</button>
          <span>{page * PAGE + 1} to {Math.min(total, (page + 1) * PAGE)} of {total.toLocaleString("en")}</span>
          <button disabled={(page + 1) * PAGE >= total} onClick={() => setPage(page + 1)}>More</button></div>
      )}
    </Drawer>
  );
}

function Entry({ start, done, retry }: { start: LoreEntry; done: () => void; retry: (ids: string[]) => void }) {
  const [e, setE] = useState(start);
  const [aliases, setAliases] = useState(start.aliases.join(", "));
  const [rename, setRename] = useState<RenamePreview | null>(null);
  const [outdated, setOutdated] = useState<string[] | null>(null);
  const [sure, setSure] = useState(false);
  const act = useAction();
  const impact = useQuery({ queryKey: ["impact", start.id], enabled: !!start.id, gcTime: 0, queryFn: () => call("lore_impact", { id: start.id }) });
  const field = (k: "sourceTerm" | "targetTerm" | "pronouns" | "speechStyle" | "notes") => ({
    value: e[k] ?? "", onChange: (x: { target: { value: string } }) => setE({ ...e, [k]: x.target.value }),
  });
  const save = () => act.run(async () => {
    const entry = { ...e, aliases: aliases.split(/[,、，]/).map((a) => a.trim()).filter(Boolean) };
    const from = start.targetTerm, to = entry.targetTerm?.trim();
    // A new spelling can be changed in the text directly, without translating again.
    if (start.id && from && to && from !== to && start.status === "approved") {
      const preview = await call("rename_preview", { entryId: start.id, from, to });
      if (preview.matches.length > 0) {
        const { targetTerm: _t, ...others } = entry;
        const { targetTerm: _s, ...before } = start;
        if (JSON.stringify(others) !== JSON.stringify(before)) await call("lore_upsert", { entry: { ...entry, targetTerm: from }, expectedRevision: start.revision });
        return setRename(preview);
      }
    }
    const saved = await call("lore_upsert", { entry, expectedRevision: start.revision });
    const same = start.id && (["sourceTerm", "targetTerm", "pronouns", "speechStyle", "status"] as const).every((k) => (saved[k] ?? "") === (start[k] ?? ""));
    const parts = saved.status === "approved" && !same ? await call("lore_impact", { id: saved.id }) : [];
    if (parts.length > 0) setOutdated(parts); else done();
  });
  const remove = () => act.run(async () => { await call("lore_delete", { id: start.id }); done(); });
  if (rename) return <ConfirmRename preview={rename} close={done} cancel={done} />;
  if (outdated) {
    return <>
      <p className="good" role="status">Saved.</p>
      <p>{count(outdated.length, "part")} already translated {outdated.length === 1 ? "mentions" : "mention"} this term. {outdated.length === 1 ? "It is" : "They are"} now marked, so you can translate {outdated.length === 1 ? "it" : "them"} again or approve {outdated.length === 1 ? "it as it is" : "them as they are"}.</p>
      <div className="row"><button className="main" onClick={() => retry(outdated)}>Translate {outdated.length === 1 ? "it" : "them"} again now</button><button onClick={done}>Later</button></div>
    </>;
  }
  return (
    <form onSubmit={(x) => { x.preventDefault(); void save(); }}>
      <label>Kind<select value={e.type} onChange={(x) => setE({ ...e, type: x.target.value as LoreType })}>{(Object.keys(TYPES) as LoreType[]).map((t) => <option key={t} value={t}>{TYPES[t]}</option>)}</select></label>
      <label>{e.type === "style_rule" ? "Rule" : "Original"}<input required maxLength={500} {...field("sourceTerm")} /></label>
      {e.type !== "style_rule" && <>
        <label>Translation<input required={e.status === "approved"} maxLength={500} {...field("targetTerm")} /></label>
        <label>Other forms in the original <span className="hint">separated by commas</span><input value={aliases} onChange={(x) => setAliases(x.target.value)} /></label>
      </>}
      {e.type === "character" && <>
        <label>Pronouns<input list="pronouns" maxLength={500} {...field("pronouns")} /></label>
        <datalist id="pronouns"><option value="he/him" /><option value="she/her" /><option value="they/them" /></datalist>
        <label>How they speak<input maxLength={500} {...field("speechStyle")} /></label>
      </>}
      <label>Notes for the model<input maxLength={500} {...field("notes")} /></label>
      <label>Find it<select value={e.matchMode} onChange={(x) => setE({ ...e, matchMode: x.target.value as MatchMode })}>{(Object.keys(MATCH) as MatchMode[]).map((m) => <option key={m} value={m}>{MATCH[m]}</option>)}</select></label>
      {impact.data && impact.data.length > 0 && <p className="note">{count(impact.data.length, "translated part")} {impact.data.length === 1 ? "mentions" : "mention"} this term. Changing it marks {impact.data.length === 1 ? "that part" : "those parts"} as outdated.</p>}
      <Problem>{act.error}</Problem>
      <div className="row">
        <button className="main" disabled={act.busy}>Save</button><button type="button" onClick={done}>Cancel</button>
        {start.id && (sure ? <button type="button" disabled={act.busy} onClick={() => void remove()}>Yes, delete it</button> : <button type="button" className="quiet" onClick={() => setSure(true)}>Delete</button>)}
      </div>
    </form>
  );
}

function Incoming({ p, done }: { p: LoreImportPreview; done: () => void }) {
  const act = useAction();
  const commit = (approveAll: boolean) => act.run(async () => { await call("lore_import_commit", { previewId: p.previewId, approveAll }); done(); });
  return <>
    <p>{count(p.entries.length, "new term")}{p.conflicts > 0 && `, ${p.conflicts} of them different from what this book uses now`}.</p>
    {p.warnings.map((w) => <p className="note" key={w}>{w}</p>)}
    <ul className="terms">{p.entries.slice(0, 50).map((e) => <li key={e.id}><div><strong>{e.targetTerm}</strong> <span lang="und">{e.sourceTerm}</span>{e.supersedesId && <small>Replaces a term you already have</small>}</div></li>)}</ul>
    {p.entries.length > 50 && <p className="hint">And {p.entries.length - 50} more.</p>}
    <Problem>{act.error}</Problem>
    <div className="row">
      {p.entries.length > 0 && <><button className="main" disabled={act.busy} onClick={() => void commit(false)}>Add them for review</button><button disabled={act.busy} onClick={() => void commit(true)}>Add and approve all</button></>}
      <button onClick={done}>Cancel</button>
    </div>
  </>;
}
