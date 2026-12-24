import { joined, tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { Fragment, type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Place } from "../App";
import type { Bookmark, ChapterNode, ProjectOverview } from "../bindings";
import { call, desktop } from "../ipc/client";
import { command, elsewhere, plain } from "../lib/keys";
import { client, explain, forgetBook, useBook, useChapter, useRun } from "../lib/state";
import { Target, useTarget } from "../lib/target";
import { useLook } from "../lib/look";
import { chapterName } from "../lib/leftOut";
import { chapterOf, lastPlace, placeIn, remember } from "../lib/place";
import { Bookmarks, useBookmarks } from "../editor/Bookmarks";
import { Find } from "../editor/Find";
import { refresh } from "../editor/Row";
import { Workspace } from "../editor/Workspace";
import { Problem, useAction } from "../parts/basics";
import { FarAhead, isFar, useReading } from "../parts/Ahead";
import { AddChapters } from "../parts/AddChapters";
import { Appearance } from "../parts/Appearance";
import { Export } from "../parts/Export";
import { Help } from "../parts/Help";
import { LeftOutPage } from "../parts/LeftOutPage";
import { Menu } from "../parts/Menu";
import { Picture } from "../parts/Picture";
import { Passage } from "../parts/Passage";
import { Questions } from "../parts/Questions";
import { SeriesNames } from "../parts/Series";
import { Shortcuts } from "../parts/Shortcuts";
import { StartPanel } from "../parts/StartPanel";
import { StatusBar } from "../parts/StatusBar";
import { Uncertain } from "../parts/Uncertain";
import { ViewSwitch } from "../parts/ViewSwitch";

export type Panel = "questions" | "uncertain" | "export" | "series" | "look" | "find" | "bookmarks" | "keys" | "help" | null;
/** Where to go in a chapter. `open` also shows the original. */
interface Target { id: string; open: boolean }

const HIDDEN = "chapters-hidden";
const wasHidden = () => { try { return localStorage.getItem(HIDDEN) === "1"; } catch { return false; } };
const finished = (c: ChapterNode) => c.chunks.length > 0 && c.chunks.every((k) => k.status !== "pending" && k.status !== "translating");

export function Book({ id, go }: { id: string; go: (p: Place) => void }) {
  const book = useBook(id);
  const [chapter, setChapter] = useState<string | null>(null);
  const [panel, setPanel] = useState<Panel>(null);
  const { job, reading } = useRun(id);
  const [target, setTarget] = useState<Target | null>(null);
  const [query, setQuery] = useState("");
  const [hidden, setHidden] = useState(wasHidden);
  const [full, setFull] = useFullScreen();
  const marks = useBookmarks(id).data;
  const here = useRef<HTMLButtonElement>(null);
  const hide = (on: boolean) => { setHidden(on); try { localStorage.setItem(HIDDEN, on ? "1" : "0"); } catch { /* until iveq closes */ } };
  const back = () => { void call("project_close", {}); void client.invalidateQueries({ queryKey: ["books"] }); go({ at: "library" }); forgetBook(); };
  const setup = () => go({ at: "setup", back: { at: "book", id } });
  const show = useCallback((c: string, paragraph: string | null = null, open = false) => {
    setChapter(c); setTarget(paragraph ? { id: paragraph, open } : null); setPanel(null);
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

  const reader = view === "reader";
  useEffect(() => { here.current?.scrollIntoView({ block: "nearest" }); }, [open, view, hidden, full]);
  useEffect(() => {
    if (!reader) return;
    const turn = (by: number) => { const c = chapters[chapters.findIndex((x) => x.id === open) + by]; if (open && c) show(c.id); };
    const keys = (e: KeyboardEvent) => {
      if (elsewhere(e)) return;
      if (command(e) && e.key.toLowerCase() === "f") { if (started) setPanel("find"); }
      else if (e.key === "F11") setFull(!full);
      else if (e.key === "Escape" && full) setFull(false);
      else if (!plain(e)) return;
      else if (e.key === "[") turn(-1);
      else if (e.key === "]") turn(1);
      else if (e.key === "?") setPanel("keys");
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  });
  useEffect(() => { if (view === "editor") setFull(false); }, [view]);

  if (book.error) return <main className="page narrow"><Problem>{explain(book.error)}</Problem><button onClick={back}>{tr("Back to your books")}</button></main>;
  if (!book.data) return <main className="page"><p>{tr("Opening…")}</p></main>;
  const b = book.data;
  if (b.view === "editor") return <Target value={b.targetLang}><Workspace book={b} back={back} setup={setup} /></Target>;
  const shown = b.chapters.find((c) => c.id === open);
  const title = (c: string) => { const x = b.chapters.find((y) => y.id === c); return x ? chapterName(x) : ""; };
  const alone = hidden || full;

  return (
    <Target value={b.targetLang}><div className={`reader${alone ? " alone" : ""}`}>
      {full && <button className="leave" onClick={() => setFull(false)}>{tr("Leave full screen")}</button>}
      {!alone && <nav aria-label={tr("Chapters")}>
        <button className="quiet" onClick={back}>{tr("Your books")}</button>
        <h1>{b.title}</h1>
        <AddChapters />
        <ol>
          {b.chapters.map((c) => {
            const state = c.leftOut ? "left" : finished(c) ? "ready" : c.chunks.some((k) => k.status !== "pending") ? "working" : "waiting";
            return (
              <li key={c.id}>
                <button ref={c.id === open ? here : undefined} aria-current={c.id === open ? "page" : undefined} className={state} onClick={() => show(c.id)}>
                  <span lang={c.translatedTitle ? b.targetLang : c.title || !c.leftOut ? "und" : undefined}>{chapterName(c)}</span>
                  {state !== "ready" && <small>{state === "left" ? tr("left out") : state === "working" ? tr("in progress") : tr("not yet")}</small>}
                </button>
              </li>
            );
          })}
        </ol>
      </nav>}
      <div className="desk">
        {!full && <div className="bars">
          <Tools b={b} setPanel={setPanel} started={started} bookmarks={marks?.length ?? 0} full={() => setFull(true)} hide={hidden ? null : () => hide(true)}>
            {hidden && <><button onClick={back}>{tr("Your books")}</button><button onClick={() => hide(false)}>{tr("Show chapters")}</button></>}
          </Tools>
          <StatusBar book={b} started={started} openQuestions={() => setPanel("questions")} openSeries={() => setPanel("series")} setup={setup} />
        </div>}
        <div className="content" tabIndex={-1}>
          {shown?.leftOut ? <LeftOutPage key={shown.id} book={id} chapter={shown} lang={b.sourceLang} started={started} target={target?.id ?? null} show={show} /> : shown && started && isFar(b, shown) ? <FarAhead key={shown.id} book={b} chapter={shown} /> : open ? <Chapter book={id} chapter={open} target={target} start={place} show={show} marks={marks ?? []} alone={alone} /> : job ? <p className="start">{reading ? tr("Reading the earlier volumes first. After that, you can check the names iveq found.") : tr("Translating the first chapter. It will appear here.")}</p>
            : b.resumableJob?.pauseReason === "series_review" ? <p className="start">{tr("Nothing has been translated yet. The first chapter comes next.")}</p> : <StartPanel book={b} setup={setup} />}
        </div>
      </div>
      {panel === "questions" && <Questions book={id} close={() => setPanel(null)} />}
      {panel === "series" && <SeriesNames book={id} close={() => setPanel(null)} />}
      {panel === "uncertain" && <Uncertain book={id} close={() => setPanel(null)} show={(c, p) => show(c, p, true)} />}
      {panel === "find" && <Find reading book={id} query={query} setQuery={setQuery} title={title} close={() => setPanel(null)} show={show} />}
      {panel === "bookmarks" && <Bookmarks reading book={id} title={title} close={() => setPanel(null)} show={show} />}
      {panel === "help" && <Help view="reader" close={() => setPanel(null)} />}
      {panel === "keys" && <Shortcuts view="reader" close={() => setPanel(null)} />}
      {panel === "look" && <Appearance close={() => setPanel(null)} />}
      {panel === "export" && <Export source={b.sourceLang} close={() => setPanel(null)} />}
    </div></Target>
  );
}

/** Fills the screen with the text. The window follows, and gets its size back when the book is left. */
function useFullScreen() {
  const [full, setFull] = useState(false);
  useEffect(() => {
    if (!full) return;
    desktop("fullscreen", { on: true });
    return () => desktop("fullscreen", { on: false });
  }, [full]);
  return [full, setFull] as const;
}

function Tools({ b, setPanel, started, bookmarks, full, hide, children }: { b: ProjectOverview; setPanel: (p: Panel) => void; started: boolean; bookmarks: number; full: () => void; hide: (() => void) | null; children: ReactNode }) {
  const uncertain = b.chapters.reduce((n, c) => n + c.chunks.reduce((m, k) => m + k.openIssues, 0), 0);
  const act = useAction();
  const [copied, setCopied] = useState<string | null>(null);
  const copy = () => act.run(async () => { const path = await call("project_save_copy", {}); if (path) setCopied(path); });
  const view = <><ViewSwitch view="reader" />{children}<span className="grow" />{started && <button onClick={() => setPanel("find")}>{tr("Find")}</button>}<button onClick={() => setPanel("look")}>{tr("Appearance")}</button></>;
  const more = <Menu label={tr("More")} items={[
    bookmarks > 0 && { text: tr("Bookmarks ({n})", { n: bookmarks }), run: () => setPanel("bookmarks") },
    hide && { text: tr("Hide chapters"), run: hide },
    started && { text: tr("Save a copy"), run: () => void copy(), disabled: act.busy },
    { text: tr("Full screen"), run: full, keys: "F11" },
    { text: tr("Keyboard shortcuts"), run: () => setPanel("keys"), keys: "?" },
    { text: tr("Help"), run: () => setPanel("help") },
  ]} />;
  if (!started) return <div className="tools">{view}{more}</div>;
  return (
    <div className="tools">
      {view}
      {b.openQuestions > 0 && <button onClick={() => setPanel("questions")}>{tr("{n} question|{n} questions", { n: b.openQuestions })}</button>}
      {uncertain > 0 && <button onClick={() => setPanel("uncertain")}>{tr("Uncertain passages")}</button>}
      <button onClick={() => setPanel("export")}>{tr("Save as EPUB")}</button>
      {more}
      <Problem>{act.error}</Problem>
      {copied && <div className="notice saved-copy"><p role="status">{joined([tr("Saved to {path}", { path: copied }), tr("You can open this file in iveq on another computer.")])}</p>
        <div className="row small"><button onClick={() => void call("export_reveal", {})}>{tr("Show in folder")}</button><button className="quiet" onClick={() => setCopied(null)}>{tr("Close")}</button></div></div>}
    </div>
  );
}

/** The passage at the top of the page. */
function topmost(box: Element) {
  const line = box.getBoundingClientRect().top + 8;
  return [...box.querySelectorAll(".passage")].find((p) => p.getBoundingClientRect().bottom > line);
}

function Chapter({ book, chapter, target, start, show, marks, alone }: { book: string; chapter: string; target: Target | null; start: string | null; show: (c: string) => void; marks: Bookmark[]; alone: boolean }) {
  const q = useChapter(book, chapter);
  const pictures = useQuery({ queryKey: ["pictures", book, chapter], queryFn: () => call("chapter_pictures", { chapterId: chapter }) });
  const lang = useTarget();
  const { job } = useRun(book);
  const [selected, setSelected] = useState<string | null>(null);
  const marked = (id: string) => marks.some((m) => m.paragraphId === id);
  const toggle = (id: string) => void act.run(async () => { await call("bookmark_set", { paragraphId: id, on: !marked(id) }); await refresh(); });
  const act = useAction();
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== "b" || !plain(e) || elsewhere(e)) return;
      const box = top.current?.closest(".content");
      const id = selected ?? (box && topmost(box)?.id);
      if (id) { e.preventDefault(); toggle(id); }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  });
  const top = useRef<HTMLElement>(null);
  // Pictures change where everything is, so they have to be known first.
  const loaded = q.data?.id === chapter && !pictures.isPending;
  useEffect(() => {
    if (!loaded) return;
    setSelected(target?.open ? target.id : null);
    // Page Down and the arrow keys move the text only if it has the focus. An open panel
    // keeps it, for example while questions are answered and the first chapter arrives.
    if (!document.querySelector("dialog[open]")) top.current?.closest<HTMLElement>(".content")?.focus({ preventScroll: true });
    const spot = target && document.getElementById(target.id);
    if (spot) {
      spot.scrollIntoView({ block: "center" });
      spot.animate([{ backgroundColor: "var(--wash)" }, { backgroundColor: "var(--wash)", offset: .5 }, {}], 2500);
    }
    else {
      const box = top.current?.closest(".content");
      const at = start && chapterOf(start) === chapter ? document.getElementById(start) : null;
      if (at && at !== box?.querySelector(".passage")) at.scrollIntoView({ block: "start", behavior: "instant" });
      else box?.scrollTo({ top: 0, behavior: "instant" });
    }
    // `start` follows the reader, but counts only when a chapter opens.
  }, [loaded, chapter, target]);
  // Another text size or width must not move the person to another passage.
  const look = useLook();
  const shape = `${look.size} ${look.font} ${look.width} ${alone}`;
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
      const first = topmost(box);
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
      <Problem>{act.error}</Problem>
      {after(null)}
      {c.paragraphs.filter((p) => p.text !== null).map((p) => (
        <Fragment key={p.id}>
          <Passage p={p} selected={selected === p.id} select={() => setSelected((s) => (s === p.id ? null : p.id))} mark={{ on: marked(p.id), toggle: () => toggle(p.id) }} />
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
