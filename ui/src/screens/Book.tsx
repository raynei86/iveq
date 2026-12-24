import { tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Place } from "../App";
import type { ChapterNode, ProjectOverview } from "../bindings";
import { call } from "../ipc/client";
import { client, explain, forgetBook, useBook, useChapter, useLive } from "../lib/state";
import { Target, useTarget } from "../lib/target";
import { useLook } from "../lib/look";
import { chapterOf, lastPlace, placeIn, remember } from "../lib/place";
import { Workspace } from "../editor/Workspace";
import { Problem, useAction } from "../parts/basics";
import { FarAhead, isFar, useReading } from "../parts/Ahead";
import { AddChapters } from "../parts/AddChapters";
import { Appearance } from "../parts/Appearance";
import { Export } from "../parts/Export";
import { Picture } from "../parts/Picture";
import { Passage } from "../parts/Passage";
import { Questions } from "../parts/Questions";
import { SeriesNames } from "../parts/Series";
import { StartPanel } from "../parts/StartPanel";
import { StatusBar } from "../parts/StatusBar";
import { Uncertain } from "../parts/Uncertain";
import { ViewSwitch } from "../parts/ViewSwitch";

export type Panel = "questions" | "uncertain" | "export" | "series" | "look" | null;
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
  const place = book.data ? placeIn(book.data) : null;
  const last = place && chapters.find((c) => c.id === chapterOf(place))?.id;
  const open = chapter ?? (started && last ? last : started ? (chapters.find((c) => c.chunks.some((k) => k.status !== "pending"))?.id ?? null) : null);
  // Coming back from the Editor view continues where the person was there.
  const view = book.data?.view;
  useEffect(() => { if (view === "editor") { setChapter(null); setTarget(null); } }, [view]);
  useReading(open, started && book.data?.view === "reader");

  if (book.error) return <main className="page narrow"><Problem>{explain(book.error)}</Problem><button onClick={back}>{tr("Back to your books")}</button></main>;
  if (!book.data) return <main className="page"><p>{tr("Opening…")}</p></main>;
  const b = book.data;
  if (b.view === "editor") return <Target value={b.targetLang}><Workspace book={b} back={back} setup={setup} /></Target>;
  const shown = b.chapters.find((c) => c.id === open);

  return (
    <Target value={b.targetLang}><div className="reader">
      <nav aria-label={tr("Chapters")}>
        <button className="quiet" onClick={back}>{tr("Your books")}</button>
        <h1>{b.title}</h1>
        <AddChapters />
        <ol>
          {b.chapters.map((c) => {
            const state = finished(c) ? "ready" : c.chunks.some((k) => k.status !== "pending") ? "working" : "waiting";
            return (
              <li key={c.id}>
                <button aria-current={c.id === open ? "page" : undefined} className={state} onClick={() => show(c.id)}>
                  <span lang={c.translatedTitle ? b.targetLang : "und"}>{c.translatedTitle ?? c.title ?? tr("Section {n}", { n: c.ordinal })}</span>
                  {state !== "ready" && <small>{state === "working" ? tr("in progress") : tr("not yet")}</small>}
                </button>
              </li>
            );
          })}
        </ol>
      </nav>
      <div className="desk">
        <div className="bars">
          <Tools b={b} setPanel={setPanel} started={started} />
          <StatusBar book={b} started={started} openQuestions={() => setPanel("questions")} openSeries={() => setPanel("series")} setup={setup} />
        </div>
        <div className="content" tabIndex={-1}>
          {shown && started && isFar(b, shown) ? <FarAhead key={shown.id} book={b} chapter={shown} /> : open ? <Chapter book={id} chapter={open} target={target} start={place} show={show} /> : job ? <p className="start">{reading ? tr("Reading the earlier volumes first. After that, you can check the names iveq found.") : tr("Translating the first chapter. It will appear here.")}</p>
            : b.resumableJob?.pauseReason === "series_review" ? <p className="start">{tr("Nothing has been translated yet. The first chapter comes next.")}</p> : <StartPanel book={b} setup={setup} />}
        </div>
      </div>
      {panel === "questions" && <Questions book={id} close={() => setPanel(null)} />}
      {panel === "series" && <SeriesNames book={id} close={() => setPanel(null)} />}
      {panel === "uncertain" && <Uncertain book={id} close={() => setPanel(null)} show={show} />}
      {panel === "look" && <Appearance close={() => setPanel(null)} />}
      {panel === "export" && <Export source={b.sourceLang} close={() => setPanel(null)} />}
    </div></Target>
  );
}

function Tools({ b, setPanel, started }: { b: ProjectOverview; setPanel: (p: Panel) => void; started: boolean }) {
  const uncertain = b.chapters.reduce((n, c) => n + c.chunks.reduce((m, k) => m + k.openIssues, 0), 0);
  const act = useAction();
  const view = <><ViewSwitch view="reader" /><span className="grow" /><button onClick={() => setPanel("look")}>{tr("Appearance")}</button></>;
  if (!started) return <div className="tools">{view}</div>;
  return (
    <div className="tools">
      {view}
      {b.openQuestions > 0 && <button onClick={() => setPanel("questions")}>{tr("{n} question|{n} questions", { n: b.openQuestions })}</button>}
      {uncertain > 0 && <button onClick={() => setPanel("uncertain")}>{tr("Uncertain passages")}</button>}
      <button onClick={() => void act.run(() => call("project_save_copy", {}))} title={tr("A file you can open in iveq on another computer")}>{tr("Save a copy")}</button>
      <button onClick={() => setPanel("export")}>{tr("Save as EPUB")}</button>
      <Problem>{act.error}</Problem>
    </div>
  );
}

function Chapter({ book, chapter, target, start, show }: { book: string; chapter: string; target: string | null; start: string | null; show: (c: string) => void }) {
  const q = useChapter(book, chapter);
  const pictures = useQuery({ queryKey: ["pictures", book, chapter], queryFn: () => call("chapter_pictures", { chapterId: chapter }) });
  const lang = useTarget();
  const { job } = useLive();
  const [selected, setSelected] = useState<string | null>(null);
  const top = useRef<HTMLElement>(null);
  // Pictures change where everything is, so they have to be known first.
  const loaded = q.data?.id === chapter && !pictures.isPending;
  useEffect(() => {
    if (!loaded) return;
    setSelected(target);
    // Page Down and the arrow keys move the text only if it has the focus. An open panel
    // keeps it, for example while questions are answered and the first chapter arrives.
    if (!document.querySelector("dialog[open]")) top.current?.closest<HTMLElement>(".content")?.focus({ preventScroll: true });
    const spot = target && document.getElementById(target);
    if (spot) spot.scrollIntoView({ block: "center" });
    else {
      const box = top.current?.closest(".content");
      const at = start && chapterOf(start) === chapter ? document.getElementById(start) : null;
      if (at && at !== box?.querySelector(".passage")) at.scrollIntoView({ block: "start", behavior: "instant" });
      else box?.scrollTo({ top: 0, behavior: "instant" });
    }
    // `start` follows the reader, but counts only when a chapter opens.
  }, [loaded, chapter, target]);
  // Another text size must not move the person to another passage.
  const look = useLook();
  const shape = `${look.size} ${look.font} ${look.width}`;
  const shaped = useRef(shape);
  useLayoutEffect(() => {
    if (shaped.current === shape) return;
    shaped.current = shape;
    const at = lastPlace(book) ?? start;
    if (at && chapterOf(at) === chapter) document.getElementById(at)?.scrollIntoView({ block: "start", behavior: "instant" });
  }, [shape, start, chapter]);
  useEffect(() => {
    const box = top.current?.closest(".content");
    if (!loaded || !box) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const note = () => {
      timer = undefined;
      const line = box.getBoundingClientRect().top + 8;
      const first = [...box.querySelectorAll(".passage")].find((p) => p.getBoundingClientRect().bottom > line);
      if (first) remember(book, first.id);
    };
    const soon = () => { timer ??= setTimeout(note, 300); };
    box.addEventListener("scroll", soon, { passive: true });
    soon();
    return () => { box.removeEventListener("scroll", soon); clearTimeout(timer); };
  }, [loaded, book, chapter]);
  if (q.error) return <Problem>{explain(q.error)}</Problem>;
  if (!q.data || !loaded) return null;
  const after = (id: string | null) => pictures.data?.filter((x) => x.after === id).map((x, i) => <Picture key={`${i}${x.file}`} book={book} p={x} />);
  const c = q.data;
  const missing = c.paragraphs.filter((p) => p.text === null).length;
  return (
    <article ref={top} lang={lang}>
      {after(null)}
      {c.paragraphs.filter((p) => p.text !== null).map((p) => (
        <Fragment key={p.id}>
          <Passage p={p} selected={selected === p.id} select={() => setSelected((s) => (s === p.id ? null : p.id))} />
          {after(p.id)}
        </Fragment>
      ))}
      {missing > 0 && (
        <p className="rest">{job && !job.waitingUntil ? tr("The rest of this chapter is being translated.") : missing === c.paragraphs.length ? tr("This chapter has not been translated yet.") : tr("The rest of this chapter has not been translated yet.")}</p>
      )}
      <footer className="turn">
        {c.previousId ? <button onClick={() => show(c.previousId!)}>{tr("Previous chapter")}</button> : <span />}
        {c.nextId && <button onClick={() => show(c.nextId!)}>{tr("Next chapter")}</button>}
      </footer>
    </article>
  );
}
