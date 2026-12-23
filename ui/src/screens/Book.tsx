import { useCallback, useEffect, useRef, useState } from "react";
import type { Place } from "../App";
import type { ChapterNode, ProjectOverview } from "../bindings";
import { call } from "../ipc/client";
import { client, count, explain, forgetBook, useBook, useChapter, useLive } from "../lib/state";
import { Workspace } from "../editor/Workspace";
import { Problem, useAction } from "../parts/basics";
import { FarAhead, isFar, useReading } from "../parts/Ahead";
import { Export } from "../parts/Export";
import { Passage } from "../parts/Passage";
import { Questions } from "../parts/Questions";
import { SeriesNames } from "../parts/Series";
import { StartPanel } from "../parts/StartPanel";
import { StatusBar } from "../parts/StatusBar";
import { Uncertain } from "../parts/Uncertain";
import { ViewSwitch } from "../parts/ViewSwitch";

export type Panel = "questions" | "uncertain" | "export" | "series" | null;
const finished = (c: ChapterNode) => c.chunks.length > 0 && c.chunks.every((k) => k.status !== "pending" && k.status !== "translating");

export function Book({ id, go }: { id: string; go: (p: Place) => void }) {
  const book = useBook(id);
  const [chapter, setChapter] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel>(null);
  const { job, reading } = useLive();
  const [target, setTarget] = useState<string | null>(null);
  const back = () => { void call("project_close", {}); void client.invalidateQueries({ queryKey: ["books"] }); go({ at: "library" }); forgetBook(); };
  const setup = () => go({ at: "setup", back: { at: "book", id } });
  const show = useCallback((c: string, paragraph: string | null = null) => {
    setChapter(c); setTarget(paragraph); setPanel(null);
  }, []);

  const chapters = book.data?.chapters ?? [];
  const started = chapters.some((c) => c.chunks.some((k) => k.status !== "pending"));
  const open = chapter ?? (started ? (chapters.find((c) => c.chunks.some((k) => k.status !== "pending"))?.id ?? null) : null);
  useReading(open, started && book.data?.view === "reader");

  if (book.error) return <main className="page narrow"><Problem>{explain(book.error)}</Problem><button onClick={back}>Back to your books</button></main>;
  if (!book.data) return <main className="page"><p>Opening…</p></main>;
  const b = book.data;
  if (b.view === "editor") return <Workspace book={b} back={back} setup={setup} />;
  const shown = b.chapters.find((c) => c.id === open);

  return (
    <div className="reader">
      <nav aria-label="Chapters">
        <button className="quiet" onClick={back}>Your books</button>
        <h1>{b.title}</h1>
        <ol>
          {b.chapters.map((c) => {
            const state = finished(c) ? "ready" : c.chunks.some((k) => k.status !== "pending") ? "working" : "waiting";
            return (
              <li key={c.id}>
                <button aria-current={c.id === open ? "page" : undefined} className={state} onClick={() => show(c.id)}>
                  <span>{c.englishTitle ?? c.title ?? `Section ${c.ordinal}`}</span>
                  {state !== "ready" && <small>{state === "working" ? "in progress" : "not yet"}</small>}
                </button>
              </li>
            );
          })}
        </ol>
      </nav>
      <div className="content">
        <Tools b={b} setPanel={setPanel} started={started} />
        <StatusBar book={b} started={started} openQuestions={() => setPanel("questions")} openSeries={() => setPanel("series")} setup={setup} />
        {shown && started && isFar(b, shown) ? <FarAhead key={shown.id} book={b} chapter={shown} /> : open ? <Chapter book={id} chapter={open} target={target} show={show} /> : job ? <p className="start">{reading ? "Reading the earlier volumes first. After that, you can check the names iveq found." : "Translating the first chapter. It will appear here."}</p>
          : b.resumableJob?.pauseReason === "series_review" ? <p className="start">Nothing has been translated yet. The first chapter comes next.</p> : <StartPanel book={b} setup={setup} />}
      </div>
      {panel === "questions" && <Questions book={id} close={() => setPanel(null)} />}
      {panel === "series" && <SeriesNames book={id} close={() => setPanel(null)} />}
      {panel === "uncertain" && <Uncertain book={id} close={() => setPanel(null)} show={show} />}
      {panel === "export" && <Export close={() => setPanel(null)} />}
    </div>
  );
}

function Tools({ b, setPanel, started }: { b: ProjectOverview; setPanel: (p: Panel) => void; started: boolean }) {
  const uncertain = b.chapters.reduce((n, c) => n + c.chunks.reduce((m, k) => m + k.openIssues, 0), 0);
  const act = useAction();
  const view = <><ViewSwitch view="reader" /><span className="grow" /></>;
  if (!started) return <div className="tools">{view}</div>;
  return (
    <div className="tools">
      {view}
      {b.openQuestions > 0 && <button onClick={() => setPanel("questions")}>{count(b.openQuestions, "question")}</button>}
      {uncertain > 0 && <button onClick={() => setPanel("uncertain")}>Uncertain passages</button>}
      <button onClick={() => void act.run(() => call("project_save_copy", {}))} title="A file you can open in iveq on another computer">Save a copy</button>
      <button onClick={() => setPanel("export")}>Save as EPUB</button>
      <Problem>{act.error}</Problem>
    </div>
  );
}

function Chapter({ book, chapter, target, show }: { book: string; chapter: string; target: string | null; show: (c: string) => void }) {
  const q = useChapter(book, chapter);
  const { job } = useLive();
  const [selected, setSelected] = useState<string | null>(null);
  const top = useRef<HTMLElement>(null);
  const loaded = q.data?.id === chapter;
  useEffect(() => {
    if (!loaded) return;
    setSelected(target);
    const spot = target && document.getElementById(target);
    if (spot) spot.scrollIntoView({ block: "center" });
    else top.current?.parentElement?.scrollTo(0, 0);
  }, [loaded, chapter, target]);
  if (q.error) return <Problem>{explain(q.error)}</Problem>;
  if (!q.data) return null;
  const c = q.data;
  const missing = c.paragraphs.filter((p) => p.text === null).length;
  return (
    <article ref={top} lang="en">
      {c.paragraphs.filter((p) => p.text !== null).map((p) => (
        <Passage key={p.id} p={p} selected={selected === p.id} select={() => setSelected((s) => (s === p.id ? null : p.id))} />
      ))}
      {missing > 0 && (
        <p className="rest">{job ? "The rest of this chapter is being translated." : missing === c.paragraphs.length ? "This chapter has not been translated yet." : "The rest of this chapter has not been translated yet."}</p>
      )}
      <footer className="turn">
        {c.previousId ? <button onClick={() => show(c.previousId!)}>Previous chapter</button> : <span />}
        {c.nextId && <button onClick={() => show(c.nextId!)}>Next chapter</button>}
      </footer>
    </article>
  );
}
