import { currentLang, type Key, fromApp, listed, tr } from "../lib/i18n";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import type { LoreEntry, LoreImportPreview, LoreStatus, LoreType, MatchMode, RenamePreview } from "../bindings";
import { call } from "../ipc/client";
import { client, explain } from "../lib/state";
import { Drawer, Problem, useAction } from "../parts/basics";
import { Note, Originals } from "../parts/Note";
import { ConfirmRename } from "../parts/Passage";

const TYPES: Record<LoreType, Key> = { character: "Character", location: "Place", organization: "Group", item: "Object", term: "Term", style_rule: "Style rule" };
const MATCH: Record<MatchMode, Key> = { auto: "Automatically", exact: "Anywhere, even inside words", word: "Only as a whole word", always: "In every part of the book" };
const STATUS: Record<LoreStatus, Key> = { pending_review: "To review", approved: "Approved", rejected: "Rejected" };
/** Stored in this form for the model. */
const PRONOUNS: Record<string, Key> = { "he/him": "He", "she/her": "She", "they/them": "They" };
const PAGE = 100;
const changed = () => Promise.all(["terms", "tree", "book", "questions", "rows"].map((k) => client.invalidateQueries({ queryKey: [k] })));
const NEW: LoreEntry = {
  id: "", type: "character", sourceTerm: "", targetTerm: null, aliases: [], pronouns: null, speechStyle: null, notes: null,
  matchMode: "auto", status: "approved", supersedesId: null, origin: "human", evidenceParagraphId: null, revision: 0,
};

/** Words marked in a passage, to become a term. */
export interface NewTerm { text: string; source: boolean }
interface Props { term: NewTerm | null; book: string; pending: number; close: () => void; show: (chapter: string, paragraph?: string) => void; retry: (ids: string[]) => void }

/** The entry that already has these words, or a new one with them filled in. */
async function entryFor({ text, source }: NewTerm): Promise<LoreEntry> {
  if (!text) return NEW;
  const same = (t: string | null) => t?.normalize("NFKC").toLowerCase() === text.normalize("NFKC").toLowerCase();
  const { entries } = await call("lore_list", { filter: { status: null, entryType: null, query: text, page: 0 } });
  const known = entries.find((e) => e.status !== "rejected" && !e.supersedesId && e.type !== "style_rule" && (source ? [e.sourceTerm, ...e.aliases] : [e.targetTerm]).some(same));
  return known ?? { ...NEW, sourceTerm: source ? text : "", targetTerm: source ? null : text };
}

export function Glossary({ term, book, pending, close, show, retry }: Props) {
  const [status, setStatus] = useState<LoreStatus | null>(pending > 0 ? "pending_review" : null);
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [editing, setEditing] = useState<LoreEntry | null>(null);
  const [incoming, setIncoming] = useState<LoreImportPreview | null>(null);
  const [original, setOriginal] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const act = useAction();
  const [looking, setLooking] = useState(term !== null);
  useEffect(() => { if (term) void act.run(async () => setEditing(await entryFor(term))).finally(() => setLooking(false)); }, []);
  const list = useQuery({
    queryKey: ["terms", book, status, query, page], placeholderData: keepPreviousData,
    queryFn: () => call("lore_list", { filter: { status, entryType: null, query: query || null, page } }),
  });
  const entries = list.data?.entries ?? [];
  const total = list.data?.total ?? 0;
  const waiting = entries.filter((e) => e.status === "pending_review").map((e) => e.id);
  const review = (ids: string[], decision: "approve" | "reject") => act.run(async () => { await call("lore_review", { ids, decision }); setPage(0); await changed(); });
  const save = () => act.run(async () => { const path = await call("lore_export", {}); if (path) setSaid(tr("Saved to {path}", { path })); });
  const load = () => act.run(async () => setIncoming(await call("lore_import", {})));
  if (looking) return null;
  if (editing) {
    return <Drawer wide title={editing.id ? tr("Edit term") : tr("Add a term")} onClose={close}>
      <Entry start={editing} retry={(ids) => { retry(ids); close(); }} done={() => { void changed(); if (term) close(); else setEditing(null); }} />
    </Drawer>;
  }
  if (incoming) {
    return <Drawer wide title={tr("Import a glossary")} onClose={close}><Incoming p={incoming} done={() => { setIncoming(null); setStatus(null); void changed(); }} /></Drawer>;
  }
  return (
    <Drawer wide title={tr("Glossary")} onClose={close}>
      <p className="hint">{tr("Approved terms are used in every translation from now on. Terms still to review are only suggestions to the model.")}</p>
      <div className="row">
        <input type="search" aria-label={tr("Search terms")} placeholder={tr("Search")} value={query} onChange={(e) => { setQuery(e.target.value); setPage(0); }} />
        <select aria-label={tr("Show")} value={status ?? ""} onChange={(e) => { setStatus((e.target.value || null) as LoreStatus | null); setPage(0); }}>
          <option value="">{tr("All terms")}</option>
          {(Object.keys(STATUS) as LoreStatus[]).map((s) => <option key={s} value={s}>{tr(STATUS[s])}</option>)}
        </select>
      </div>
      <div className="row">
        <button className="main" onClick={() => setEditing(NEW)}>{tr("Add a term")}</button>
        <button disabled={act.busy} onClick={() => void load()}>{tr("Import")}</button>
        <button disabled={act.busy} onClick={() => void save()}>{tr("Export")}</button>
        {waiting.length > 1 && <button disabled={act.busy} onClick={() => void review(waiting, "approve")}>{tr("Approve these {n}", { n: waiting.length })}</button>}
      </div>
      {said && <p className="good" role="status">{said}</p>}
      <Problem>{act.error ?? (list.error && explain(list.error))}</Problem>
      {list.data && entries.length === 0 && <p>{query || status ? tr("No terms match.") : tr("No terms yet. iveq collects names as it translates.")}</p>}
      <Originals of={entries.flatMap((e) => [e.speechStyle, e.notes])} on={original} set={setOriginal} />
      <ul className="terms">
        {entries.map((e) => (
          <li key={e.id}>
            <div>
              <strong>{e.targetTerm ?? tr("(no translation yet)")}</strong> <span lang="und">{e.sourceTerm}</span>
              <small>{listed([tr(TYPES[e.type]), currentLang() !== "en" && PRONOUNS[e.pronouns ?? ""] ? tr(PRONOUNS[e.pronouns!]!) : e.pronouns, e.supersedesId && tr("Suggested change to an approved term"), e.status !== "approved" && tr(STATUS[e.status])])}</small>
              {e.speechStyle && <small><Note text={e.speechStyle} original={original} /></small>}
              {e.notes && <small><Note text={e.notes} original={original} /></small>}
            </div>
            <div className="row small">
              {e.status !== "approved" && <button className="main" disabled={act.busy} onClick={() => void review([e.id], "approve")}>{tr("Approve")}</button>}
              {e.status === "pending_review" && <button disabled={act.busy} onClick={() => void review([e.id], "reject")}>{tr("Reject")}</button>}
              {!e.supersedesId && <button onClick={() => setEditing(e)}>{tr("Edit")}</button>}
              {e.evidenceParagraphId && <button onClick={() => show(e.evidenceParagraphId!.split("_")[0]!, e.evidenceParagraphId!)}>{tr("See in the text")}</button>}
            </div>
          </li>
        ))}
      </ul>
      {total > PAGE && (
        <div className="row"><button disabled={page === 0} onClick={() => setPage(page - 1)}>{tr("Back")}</button>
          <span>{tr("{from} to {to} of {total}", { from: page * PAGE + 1, to: Math.min(total, (page + 1) * PAGE), total })}</span>
          <button disabled={(page + 1) * PAGE >= total} onClick={() => setPage(page + 1)}>{tr("More")}</button></div>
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
      <p className="good" role="status">{tr("Saved.")}</p>
      <p>{tr("{n} part already translated mentions this term. It is now marked, so you can translate it again or approve it as it is.|{n} parts already translated mention this term. They are now marked, so you can translate them again or approve them as they are.", { n: outdated.length })}</p>
      <div className="row"><button className="main" onClick={() => retry(outdated)}>{tr("Translate it again now|Translate them again now", { n: outdated.length })}</button><button onClick={done}>{tr("Later")}</button></div>
    </>;
  }
  return (
    <form onSubmit={(x) => { x.preventDefault(); void save(); }}>
      <label>{tr("Kind")}<select value={e.type} onChange={(x) => setE({ ...e, type: x.target.value as LoreType })}>{(Object.keys(TYPES) as LoreType[]).map((t) => <option key={t} value={t}>{tr(TYPES[t])}</option>)}</select></label>
      <label>{e.type === "style_rule" ? tr("Rule") : tr("Original")}<input required maxLength={500} data-first={!start.id && !start.sourceTerm || undefined} {...field("sourceTerm")} /></label>
      {e.type !== "style_rule" && <>
        <label>{tr("Translation")}<input required={e.status === "approved"} maxLength={500} data-first={!start.id && !!start.sourceTerm || undefined} {...field("targetTerm")} /></label>
        <label>{tr("Other forms in the original")} <span className="hint">{tr("separated by commas")}</span><input value={aliases} onChange={(x) => setAliases(x.target.value)} /></label>
      </>}
      {e.type === "character" && <>
        <label>{tr("Pronouns")}<input list="pronouns" maxLength={500} {...field("pronouns")} /></label>
        <datalist id="pronouns"><option value="he/him" /><option value="she/her" /><option value="they/them" /></datalist>
        <label>{tr("How they speak")}<input maxLength={500} {...field("speechStyle")} /></label>
      </>}
      <label>{tr("Notes for the model")}<input maxLength={500} {...field("notes")} /></label>
      <label>{tr("Find it")}<select value={e.matchMode} onChange={(x) => setE({ ...e, matchMode: x.target.value as MatchMode })}>{(Object.keys(MATCH) as MatchMode[]).map((m) => <option key={m} value={m}>{tr(MATCH[m])}</option>)}</select></label>
      {impact.data && impact.data.length > 0 && <p className="note">{tr("{n} translated part mentions this term. Changing it marks that part as outdated.|{n} translated parts mention this term. Changing it marks those parts as outdated.", { n: impact.data.length })}</p>}
      <Problem>{act.error}</Problem>
      <div className="row">
        <button className="main" disabled={act.busy}>{tr("Save")}</button><button type="button" onClick={done}>{tr("Cancel")}</button>
        {start.id && (sure ? <button type="button" disabled={act.busy} onClick={() => void remove()}>{tr("Yes, delete it")}</button> : <button type="button" className="quiet" onClick={() => setSure(true)}>{tr("Delete")}</button>)}
      </div>
    </form>
  );
}

function Incoming({ p, done }: { p: LoreImportPreview; done: () => void }) {
  const act = useAction();
  const commit = (approveAll: boolean) => act.run(async () => { await call("lore_import_commit", { previewId: p.previewId, approveAll }); done(); });
  return <>
    <p>{p.conflicts > 0 ? tr("{n} new term, {conflicts} of them different from what this book uses now.|{n} new terms, {conflicts} of them different from what this book uses now.", { n: p.entries.length, conflicts: p.conflicts }) : tr("{n} new term.|{n} new terms.", { n: p.entries.length })}</p>
    {p.warnings.map((w) => <p className="note" key={w}>{fromApp(w)}</p>)}
    <ul className="terms">{p.entries.slice(0, 50).map((e) => <li key={e.id}><div><strong>{e.targetTerm}</strong> <span lang="und">{e.sourceTerm}</span>{e.supersedesId && <small>{tr("Replaces a term you already have")}</small>}</div></li>)}</ul>
    {p.entries.length > 50 && <p className="hint">{tr("And {n} more.", { n: p.entries.length - 50 })}</p>}
    <Problem>{act.error}</Problem>
    <div className="row">
      {p.entries.length > 0 && <><button className="main" disabled={act.busy} onClick={() => void commit(false)}>{tr("Add them for review")}</button><button disabled={act.busy} onClick={() => void commit(true)}>{tr("Add and approve all")}</button></>}
      <button onClick={done}>{tr("Cancel")}</button>
    </div>
  </>;
}
