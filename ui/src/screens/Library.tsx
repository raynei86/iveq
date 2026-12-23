import type { Place } from "../App";
import { TARGETS } from "../lib/target";
import { call } from "../ipc/client";
import { client, useBooks, useLive, useStages } from "../lib/state";
import { useState } from "react";
import { Appearance } from "../parts/Appearance";
import { Problem, useAction } from "../parts/basics";

const LANGUAGE = { ja: "Japanese", zh: "Chinese", ko: "Korean" } as const;

export function Library({ go }: { go: (p: Place) => void }) {
  const books = useBooks();
  const stages = useStages();
  const { job } = useLive();
  const act = useAction();
  const [looking, setLooking] = useState(false);
  const add = () => act.run(async () => {
    const preview = await call("ingest_pick_file", {});
    if (preview) go({ at: "import", preview });
  });
  const openCopy = () => act.run(async () => {
    const id = await call("project_open_copy", {});
    if (id) { await client.invalidateQueries({ queryKey: ["books"] }); go({ at: "book", id }); }
  });
  const remove = (id: string, title: string) => {
    if (confirm(`Delete “${title}” and its translation from iveq? Files you saved elsewhere are kept.`)) {
      void act.run(async () => { await call("project_delete", { projectId: id }); await client.invalidateQueries({ queryKey: ["books"] }); });
    }
  };
  const list = books.data ?? [];
  return (
    <main className="page">
      <header className="page-head">
        <h1>Your books</h1>
        <div className="row">
          {list.length > 0 && <button className="main" onClick={add} disabled={act.busy}>Add a book</button>}
          <button onClick={() => setLooking(true)}>Appearance</button>
          <button onClick={() => go({ at: "setup", back: { at: "library" } })}>Translation service</button>
        </div>
      </header>
      <Problem>{act.error}</Problem>
      {books.isSuccess && list.length === 0 && (
        <section className="welcome">
          <h2>Read Japanese, Chinese and Korean novels in English or Chinese</h2>
          <p>Add a novel as an EPUB, TXT or HTML file. iveq translates it into English or Simplified Chinese, chapter by chapter, and you can read each chapter as soon as it is ready.</p>
          <div className="row"><button className="main" onClick={add} disabled={act.busy}>{act.busy ? "Opening…" : "Add a book"}</button></div>
          {stages.isSuccess && stages.data.length === 0 && (
            <p className="hint">Translating needs an account with an AI service. You can look around first and <button className="link" onClick={() => go({ at: "setup", back: { at: "library" } })}>set that up</button> later.</p>
          )}
        </section>
      )}
      {list[0]?.reading && (
        <section className="continue">
          <p><strong>{list[0].title}</strong><small>{list[0].reading}</small></p>
          <button className="main" onClick={() => go({ at: "book", id: list[0]!.id })}>Continue reading</button>
        </section>
      )}
      <ul className="shelf">
        {list.map((b) => {
          const part = b.totalChunks ? b.doneChunks / b.totalChunks : 0;
          return (
            <li key={b.id}>
              <button className="book" onClick={() => go({ at: "book", id: b.id })}>
                <strong>{b.title}</strong>
                <span>{LANGUAGE[b.sourceLang]} to {TARGETS[b.targetLang]}</span>
                <span className="meter" aria-hidden="true"><i style={{ width: `${part * 100}%` }} /></span>
                <span>{part === 0 ? "Not started" : part === 1 ? "Finished" : `${Math.floor(part * 100)}% translated`}</span>
              </button>
              <button className="quiet" aria-label={`Delete ${b.title}`} disabled={!!job} title={job ? "Pause the translation first" : undefined} onClick={() => remove(b.id, b.title)}>Delete</button>
            </li>
          );
        })}
      </ul>
      <footer><button className="link" onClick={openCopy}>Open a book copied from another computer</button></footer>
      {looking && <Appearance close={() => setLooking(false)} />}
    </main>
  );
}
