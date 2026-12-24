import { type Key, currentLang, fromApp, rich, setLang, showDate, tr } from "../lib/i18n";
import type { Place } from "../App";
import type { ProjectCard, ShelfProblem, SourceLang } from "../bindings";
import { call } from "../ipc/client";
import { arrange, saveSort, savedSort, type Sort, SORTS } from "../lib/shelf";
import { client, useBooks, useStages } from "../lib/state";
import { useState } from "react";
import { Appearance } from "../parts/Appearance";
import { Problem, useAction } from "../parts/basics";
import { BookCard } from "../parts/BookCard";
import { Help } from "../parts/Help";
import { Menu } from "../parts/Menu";
import { Update } from "../parts/Update";

export const LANGUAGE: Record<SourceLang, Key> = { ja: "Japanese", zh: "Chinese", ko: "Korean" };

const PROBLEMS: Record<ShelfProblem, Key> = {
  missing: "This book's file is missing.",
  damaged: "This book's file is damaged.",
  too_new: "This book was made with a newer version of iveq. Update iveq to open it.",
  unreadable: "This book could not be read just now. Try again later.",
};

export function Library({ go }: { go: (p: Place) => void }) {
  const books = useBooks();
  const stages = useStages();
  const [sort, setSort] = useState(savedSort);
  const [query, setQuery] = useState("");
  const act = useAction();
  const [looking, setLooking] = useState(false);
  const [helping, setHelping] = useState(false);
  const add = () => act.run(async () => {
    const preview = await call("ingest_pick_file", {});
    if (preview) go({ at: "import", preview });
  });
  const openCopy = () => act.run(async () => {
    const id = await call("project_open_copy", {});
    if (id) { await client.invalidateQueries({ queryKey: ["books"] }); go({ at: "book", id }); }
  });
  const remove = (id: string, title: string) => {
    if (confirm(tr("Delete “{title}” and its translation from iveq? Files you saved elsewhere are kept.", { title }))) {
      void act.run(async () => { await call("project_delete", { projectId: id }); await client.invalidateQueries({ queryKey: ["books"] }); });
    }
  };
  const restore = (b: ProjectCard, fromBackup: boolean) => {
    if (fromBackup && !confirm(tr("Go back to the backup from {date}? iveq made it before an update. Anything you did in this book after that is not in it.", { date: showDate(b.backupFrom!) }))) return;
    void act.run(async () => { if (await call("project_restore", { projectId: b.id, fromBackup })) await client.invalidateQueries({ queryKey: ["books"] }); });
  };
  const list = books.data ?? [];
  const many = list.length >= 8;
  const shown = arrange(list, sort, many ? query : "");
  return (
    <main className="page">
      <header className="page-head">
        <h1>{tr("Your books")}</h1>
        <div className="row">
          {list.length > 0 && <button className="main" onClick={add} disabled={act.busy}>{tr("Add a book")}</button>}
          <button onClick={() => setLooking(true)}>{tr("Appearance")}</button>
          <button onClick={() => go({ at: "setup", back: { at: "library" } })}>{tr("Translation service")}</button>
          <button onClick={() => setHelping(true)}>{tr("Help")}</button>
        </div>
      </header>
      <Problem>{act.error}</Problem>
      <Update />
      {books.isSuccess && list.length === 0 && (
        <section className="welcome">
          <h2>{tr("Read Japanese, Chinese and Korean novels in English or Chinese")}</h2>
          <p>{tr("Add a novel as an EPUB, TXT or HTML file. iveq translates it into English or Simplified Chinese, chapter by chapter, and you can read each chapter as soon as it is ready.")}</p>
          <div className="row"><button className="main" onClick={add} disabled={act.busy}>{act.busy ? tr("Opening…") : tr("Add a book")}</button></div>
          {stages.isSuccess && stages.data.length === 0 && (
            <p className="hint">{rich("Translating needs an account with an AI service. You can look around first and {link} later.", { link: <button className="link" onClick={() => go({ at: "setup", back: { at: "library" } })}>{tr("set that up")}</button> })}</p>
          )}
        </section>
      )}
      {list[0]?.reading && (
        <section className="continue">
          <p><strong>{list[0].title}</strong><small>{fromApp(list[0].reading)}</small></p>
          <button className="main" onClick={() => go({ at: "book", id: list[0]!.id })}>{tr("Continue reading")}</button>
        </section>
      )}
      {list.length > 1 && (
        <div className="row sorting">
          {many && <input type="search" aria-label={tr("Search your books")} placeholder={tr("Search your books")} value={query} onChange={(e) => setQuery(e.target.value)} />}
          <span className="grow" />
          <label>{tr("Sort by")} <select value={sort} onChange={(e) => { const s = e.target.value as Sort; setSort(s); saveSort(s); }}>{(Object.keys(SORTS) as Sort[]).map((s) => <option key={s} value={s}>{tr(SORTS[s])}</option>)}</select></label>
        </div>
      )}
      {list.length > 0 && shown.length === 0 && <p role="status">{tr("No book has this name.")}</p>}
      <ul className="shelf">
        {shown.map((b) => {
          const lost = b.problem === "missing" || b.problem === "damaged";
          return (
            <li key={b.id}>
              {b.problem ? (
                <div className="book lost">
                  <strong>{b.title}</strong>
                  <p className="note">{tr(PROBLEMS[b.problem])}</p>
                  {lost && <div className="stack small">
                    {b.backupFrom && <button disabled={act.busy} onClick={() => restore(b, true)}>{tr("Use iveq's backup")}</button>}
                    <button disabled={act.busy} onClick={() => restore(b, false)}>{tr("Choose a saved copy")}</button>
                  </div>}
                </div>
              ) : <BookCard b={b} open={() => go({ at: "book", id: b.id })} remove={() => remove(b.id, b.title)} />}
              {b.problem && <div className="under"><span className="grow" /><Menu quiet label="⋯" name={tr("More for {title}", { title: b.title })} items={[{ text: tr("Delete"), run: () => remove(b.id, b.title) }]} /></div>}
            </li>
          );
        })}
      </ul>
      <footer className="row spread">
        <button className="link" onClick={openCopy}>{tr("Open a book copied from another computer")}</button>
        {/* Named in its own language, for someone who cannot read this one. */}
        {currentLang() === "en" ? <button className="link" lang="zh-Hans" onClick={() => setLang("zh-Hans")}>中文</button> : <button className="link" lang="en" onClick={() => setLang("en")}>English</button>}
      </footer>
      {helping && <Help close={() => setHelping(false)} />}
      {looking && <Appearance close={() => setLooking(false)} />}
    </main>
  );
}
