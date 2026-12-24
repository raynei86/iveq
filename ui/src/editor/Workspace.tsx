import { type Key, tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import type { ChapterNode, ProjectOverview, SummaryKind } from "../bindings";
import { call } from "../ipc/client";
import { useNote } from "../lib/notes";
import { client, explain, useLive, useProviders, useRows, useStages, useTree } from "../lib/state";
import { chapterOf, placeIn } from "../lib/place";
import { Drawer, Problem, useAction } from "../parts/basics";
import { FarAhead, isFar, useReading } from "../parts/Ahead";
import { AddChapters } from "../parts/AddChapters";
import { Export } from "../parts/Export";
import { SeriesNames } from "../parts/Series";
import { Translated } from "../parts/Note";
import { StartPanel } from "../parts/StartPanel";
import { StatusBar } from "../parts/StatusBar";
import { ViewSwitch } from "../parts/ViewSwitch";
import { Bookmarks, useBookmarks } from "./Bookmarks";
import { Chapter } from "./Chapter";
import { Find } from "./Find";
import { Glossary, type NewTerm } from "./Glossary";
import { type Filter, hasProblem, marked, matches, partState, summary } from "./logic";

const FILTERS: Record<Filter, Key> = { all: "All chapters", problems: "To check", unapproved: "Not approved" };
type Panel = "term" | "bookmarks" | "find" | "glossary" | "series" | "summary" | "approve" | "export" | "keys" | null;
const name = (c: ChapterNode) => (c.ordinal === 0 ? tr("Titles and contents") : c.translatedTitle ?? c.title ?? tr("Section {n}", { n: c.ordinal }));

export function Workspace({ book: b, back, setup }: { book: ProjectOverview; back: () => void; setup: () => void }) {
  const tree = useTree(b.id);
  const bookmarks = useBookmarks(b.id).data?.length ?? 0;
  const [place, setPlace] = useState<{ chapter: string; target: string | null; n: number } | null>(null);
  const [start] = useState(() => placeIn(b));
  const [filter, setFilter] = useState<Filter>("all");
  const [panel, setPanel] = useState<Panel>(null);
  const [term, setTerm] = useState<NewTerm | null>(null);
  const [query, setQuery] = useState("");
  const [retrying, setRetrying] = useState<string[]>([]);
  const [part, setPart] = useState<string | null>(null);
  const again = useAction();
  const { job } = useLive();
  const show = useCallback((chapter: string, target: string | null = null) => {
    setPlace((p) => ({ chapter, target, n: (p?.n ?? 0) + 1 }));
    setPanel(null);
  }, []);
  // Without a new text the last search comes back, to go through its passages one by one.
  const find = useCallback((text: string | null) => {
    if (text) setQuery(text);
    setPanel("find");
  }, []);
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      // On a Mac, Ctrl+F moves the cursor.
      const mod = /Mac/.test(navigator.platform) ? e.metaKey : e.ctrlKey;
      if (!mod || e.altKey || e.shiftKey || e.key.toLowerCase() !== "f" || document.querySelector("dialog[open]")) return;
      e.preventDefault();
      find(marked());
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [find]);
  const retry = (ids: string[]) => void again.run(async () => {
    setRetrying(ids);
    try {
      const n = await call("chunk_retry", { chunkIds: ids });
      if (n === 0) again.setError(tr("Nothing changed. The model gave no better text, or you wrote these passages yourself."));
    } finally {
      setRetrying([]);
      await Promise.all(["rows", "tree", "book"].map((k) => client.invalidateQueries({ queryKey: [k] })));
    }
  });

  const started = (tree.data ?? []).some((c) => c.chunks.some((k) => k.status !== "pending"));
  const last = tree.data?.find((c) => start && c.id === chapterOf(start))?.id;
  const chapter = place?.chapter ?? last ?? (tree.data?.find((c) => c.ordinal > 0) ?? tree.data?.[0])?.id;
  const far = b.chapters.find((c) => c.id === chapter);
  useReading(chapter, started);

  if (tree.error) return <main className="page narrow"><Problem>{explain(tree.error)}</Problem><button onClick={back}>{tr("Back to your books")}</button></main>;
  if (!tree.data) return <main className="page"><p>{tr("Opening…")}</p></main>;
  const all = tree.data;
  const chunks = all.flatMap((c) => c.chunks);
  const title = (id: string) => { const c = all.find((x) => x.id === id); return c ? name(c) : ""; };
  const ahead = !!far && started && isFar(b, far);
  const shown = all.filter((c) => c.id === chapter || matches(c, filter));
  return (
    <div className="reader editor">
      <nav aria-label={tr("Chapters")}>
        <a className="skip" href="#text" onClick={(e) => { e.preventDefault(); document.querySelector<HTMLElement>(".pair.active")?.focus(); }}>{tr("Skip to the text")}</a>
        <button className="quiet" onClick={back}>{tr("Your books")}</button>
        <h1>{b.title}</h1>
        <AddChapters />
        {bookmarks > 0 && <button className="add" onClick={() => setPanel("bookmarks")}>{tr("Bookmarks ({n})", { n: bookmarks })}</button>}
        <select aria-label={tr("Show chapters")} value={filter} onChange={(e) => setFilter(e.target.value as Filter)}>
          {(Object.keys(FILTERS) as Filter[]).map((f) => <option key={f} value={f}>{tr(FILTERS[f])} ({all.filter((c) => matches(c, f)).length.toLocaleString("en")})</option>)}
        </select>
        <select aria-label={tr("Chapter")} value={chapter ?? ""} onChange={(e) => show(e.target.value)}>
          {shown.map((c) => (
            <option key={c.id} value={c.id} lang={c.ordinal === 0 ? undefined : c.translatedTitle ? b.targetLang : "und"}>{[name(c), summary(c)].filter(Boolean).join(" · ")}</option>
          ))}
        </select>
        {chapter && !ahead && <Parts key={chapter} book={b.id} chapter={chapter} tree={all} current={part} retrying={retrying} show={show} />}
      </nav>
      <div className="desk">
        <div className="bars">
          <div className="tools">
            <ViewSwitch view="editor" />
            <span className="grow" />
            <button onMouseDown={(e) => e.preventDefault()} onClick={() => find(marked())}>{tr("Find")}</button>
            <button onClick={() => setPanel("glossary")}>{b.pendingLore > 0 ? tr("Glossary ({n} to review)", { n: b.pendingLore }) : tr("Glossary")}</button>
            <button onClick={() => setPanel("summary")}>{tr("Summary")}</button>
            {started && <button onClick={() => setPanel("approve")}>{tr("Approve clean parts")}</button>}
            {started && <button onClick={() => setPanel("export")}>{tr("Save as EPUB")}</button>}
            <button onClick={() => setPanel("keys")}>{tr("Shortcuts")}</button>
          </div>
          {(started || job || b.resumableJob) && <StatusBar book={b} started={started} setup={setup} openQuestions={() => setPanel("glossary")} openSeries={() => setPanel("series")} editor={{ chunks, retry, retrying: retrying.length }} />}
          <Problem>{again.error}</Problem>
        </div>
        <div className="content">
          {!started && !job && !b.resumableJob && place === null ? <StartPanel book={b} setup={setup} />
            : far && ahead ? <FarAhead key={far.id} book={b} chapter={far} />
            : chapter && <Chapter key={chapter} book={b.id} chapter={chapter} target={place ? place.target : last ? start : null} visit={place?.n ?? 0} tree={all} retrying={retrying} onPart={setPart} show={show} retry={retry} find={find} addTerm={(t) => { setTerm(t); setPanel("term"); }} help={() => setPanel("keys")} />}
        </div>
      </div>
      {panel === "find" && <Find book={b.id} query={query} setQuery={setQuery} title={title} close={() => setPanel(null)} show={show} />}
      {panel === "bookmarks" && <Bookmarks book={b.id} title={title} close={() => setPanel(null)} show={show} />}
      {(panel === "glossary" || panel === "term") && <Glossary key={panel} term={panel === "term" ? term : null} book={b.id} pending={b.pendingLore} close={() => setPanel(null)} show={show} retry={retry} />}
      {panel === "series" && <SeriesNames book={b.id} close={() => setPanel(null)} />}
      {panel === "summary" && chapter && <Summary chapter={chapter} title={name(all.find((c) => c.id === chapter)!)} close={() => setPanel(null)} />}
      {panel === "approve" && chapter && <ApproveClean tree={all} chapter={chapter} close={() => setPanel(null)} />}
      {panel === "export" && <Export source={b.sourceLang} editor={show} close={() => setPanel(null)} />}
      {panel === "keys" && <Keys close={() => setPanel(null)} />}
    </div>
  );
}

/** The parts of the open chapter: how far each one is, and a way to get there. */
function Parts({ book, chapter, tree, current, retrying, show }: { book: string; chapter: string; tree: ChapterNode[]; current: string | null; retrying: string[]; show: (chapter: string, paragraph: string | null) => void }) {
  const rows = useRows(book, chapter);
  const nodes = tree.find((c) => c.id === chapter)?.chunks;
  const here = useRef<HTMLButtonElement>(null);
  const loaded = !!rows.data;
  useEffect(() => { here.current?.scrollIntoView({ block: "nearest" }); }, [current, loaded]);
  return (
    <ol aria-label={tr("Parts of this chapter")}>
      {rows.data?.map((k, i) => {
        // The tree also counts comments and outdated terms, as the chapter's own summary does.
        const node = nodes?.find((n) => n.id === k.id) ?? null;
        const again = retrying.includes(k.id);
        const tone = again ? "" : node && hasProblem(node) ? "note" : k.status === "approved" ? "good" : "";
        return (
          <li key={k.id}>
            <button ref={k.id === current ? here : undefined} aria-current={k.id === current ? "true" : undefined} className={k.status === "pending" ? "waiting" : ""} onClick={() => show(chapter, k.paragraphs[0]?.id ?? null)}>
              <span>{tr("Part {n}", { n: i + 1 })}</span><small className={tone}>{again ? tr("Being translated again") : tr(partState(k.status, node))}</small>
            </button>
          </li>
        );
      })}
    </ol>
  );
}

function ApproveClean({ tree, chapter, close }: { tree: ChapterNode[]; chapter: string; close: () => void }) {
  const [done, setDone] = useState<number | null>(null);
  const act = useAction();
  const stages = useStages(), providers = useProviders();
  const critic = stages.data?.find((s) => s.stage === "critic");
  const local = ["local", "ollama"].includes(providers.data?.find((p) => p.id === critic?.providerId)?.kind ?? "");
  const clean = (c: ChapterNode[]) => c.reduce((n, x) => n + x.chunks.filter((k) => k.clean).length, 0);
  const here = clean(tree.filter((c) => c.id === chapter)), everywhere = clean(tree);
  const approve = (chapterId: string | null) => act.run(async () => {
    setDone(await call("chunk_approve_clean", { chapterId }));
    await Promise.all(["rows", "tree", "book"].map((k) => client.invalidateQueries({ queryKey: [k] })));
  });
  return (
    <Drawer title={tr("Approve clean parts")} onClose={close}>
      <p>{tr("A part is clean when it passed every automatic check and has no open problem, comment or outdated term. That is no proof that the translation is right.")}</p>
      {local && <p className="note">{tr("A model on this computer did the checks. Small models miss many mistakes.")}</p>}
      <Problem>{act.error}</Problem>
      {done !== null ? <><p className="good" role="status">{tr("Approved {n} part.|Approved {n} parts.", { n: done })}</p><button className="main" onClick={close}>{tr("Done")}</button></>
        : everywhere === 0 ? <p>{tr("There are no clean parts waiting for approval.")}</p>
          : <div className="row">
            {here > 0 && <button className="main" disabled={act.busy} onClick={() => void approve(chapter)}>{tr("Approve {n} in this chapter", { n: here })}</button>}
            <button disabled={act.busy} onClick={() => void approve(null)}>{tr("Approve {n} in the whole book", { n: everywhere })}</button>
          </div>}
    </Drawer>
  );
}

// Not kept after closing: a corrected text would come back in its old version.
function Summary({ chapter, title, close }: { chapter: string; title: string; close: () => void }) {
  const q = useQuery({ queryKey: ["summary", chapter], queryFn: () => call("summary_get", { chapterId: chapter }), gcTime: 0 });
  return (
    <Drawer wide title={tr("Summary: {title}", { title })} onClose={close}>
      <p className="hint">{tr("The model reads these before it translates later chapters. Correct anything that is wrong. Your version is never overwritten.")}</p>
      <Problem>{q.error && explain(q.error)}</Problem>
      {q.data && !q.data.chapterDigest && !q.data.storySoFar && <p>{tr("iveq writes a summary once this chapter is translated.")}</p>}
      {q.data?.chapterDigest != null && <SummaryText key={`d${chapter}`} chapter={chapter} kind="chapter_digest" label={tr("This chapter")} start={q.data.chapterDigest} />}
      {q.data?.storySoFar != null && <SummaryText key={`s${chapter}`} chapter={chapter} kind="story_so_far" label={tr("The story so far")} start={q.data.storySoFar} />}
    </Drawer>
  );
}

function SummaryText({ chapter, kind, label, start }: { chapter: string; kind: SummaryKind; label: string; start: string }) {
  const [body, setBody] = useState(start);
  const [saved, setSaved] = useState(start);
  // Comparing with `start` is not enough: it changes too once the summary is loaded again.
  const [done, setDone] = useState(false);
  const act = useAction();
  const save = () => act.run(async () => { await call("summary_set", { chapterId: chapter, kind, body }); setSaved(body); setDone(true); });
  const { foreign } = useNote(saved);
  const [correcting, setCorrecting] = useState(false);
  if (foreign && !correcting) return <section className="stack"><h3>{label}</h3><Translated text={saved} edit={() => setCorrecting(true)} /></section>;
  return (
    <form onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <label>{label}<textarea rows={8} required maxLength={20000} value={body} onChange={(e) => setBody(e.target.value)} /></label>
      {foreign && <p className="hint">{tr("The model reads this text, so please write in the same language.")}</p>}
      <Problem>{act.error}</Problem>
      <div className="row"><button className="main" disabled={act.busy || body === saved}>{tr("Save")}</button>{done && body === saved && <span className="good" role="status">{tr("Saved")}</span>}{foreign && <button type="button" onClick={() => setCorrecting(false)}>{tr("Show translation")}</button>}</div>
    </form>
  );
}

const KEYS: [string, Key][] = [
  ["↑ ↓", "Move between passages"], ["Enter", "Edit the passage"], ["N", "Next problem"], ["C", "Comment"], ["A", "Approve this part and go on"],
  ["T", "Translate the passage or the marked words again"], ["R", "Translate this part again"], ["Q", "Ask AI about the passage or the marked words"], ["B", "Bookmark, or remove it"], ["G", "Add the marked words to the glossary"], ["F", "Find this line elsewhere"], ["Ctrl+F", "Find the marked text"], ["[ ]", "Previous or next chapter"], ["?", "Show this list"],
];
const EDITING: [string, Key][] = [["Enter", "Save"], ["Ctrl+Enter", "Save and approve this part"], ["Esc", "Stop editing and keep a draft"], ["Ctrl+Z", "Undo"]];

function Keys({ close }: { close: () => void }) {
  const table = (rows: [string, Key][]) => <dl className="keys">{rows.map(([k, what]) => <div key={k}><dt><kbd>{k}</kbd></dt><dd>{tr(what)}</dd></div>)}</dl>;
  return <Drawer title={tr("Keyboard shortcuts")} onClose={close}><h3>{tr("On a passage")}</h3>{table(KEYS)}<h3>{tr("While editing")}</h3>{table(EDITING)}<p className="hint">{tr("On a Mac, use Command instead of Ctrl.")}</p></Drawer>;
}
