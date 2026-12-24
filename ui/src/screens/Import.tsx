import { fromApp, joined, tr } from "../lib/i18n";
import { useState } from "react";
import type { Place } from "../App";
import type { IngestPreview, SourceLang, TargetLang } from "../bindings";
import { call } from "../ipc/client";
import { client } from "../lib/state";
import { lastTarget, rememberTarget, TARGETS, targetsFor } from "../lib/target";
import { Problem, useAction } from "../parts/basics";
import { ChapterTicks, leftOutAtFirst, toggled } from "../parts/ChapterTicks";

export function Import({ preview: p, go }: { preview: IngestPreview; go: (p: Place) => void }) {
  const [title, setTitle] = useState(p.title);
  const [lang, setLang] = useState<SourceLang | "">(p.guessedLang ?? "");
  const [wish, setWish] = useState<TargetLang>(lastTarget);
  const offered = targetsFor(lang);
  const target = offered.includes(wish) ? wish : "en";
  const items = p.chapters.map((c, key) => ({ ...c, key }));
  const [skip, setSkip] = useState(() => leftOutAtFirst(items));
  const act = useAction();
  const save = () => act.run(async () => {
    const options = {
      title, sourceLang: lang as SourceLang, targetLang: target,
      chapterRules: { headingPattern: null, blankLineParagraphs: null, excludedChapters: [...skip] },
    };
    const id = await call("ingest_commit", { previewId: p.previewId, options });
    // A Chinese book had no choice, so it says nothing about the next one.
    if (offered.length > 1) rememberTarget(target);
    await client.invalidateQueries({ queryKey: ["books"] });
    go({ at: "book", id });
  });
  const chosen = p.chapters.length - skip.size;
  return (
    <main className="page narrow">
      <header className="page-head"><h1>{tr("Check the book")}</h1></header>
      <form onSubmit={(e) => { e.preventDefault(); void save(); }}>
        <label>{tr("Title")} <span className="hint">{tr("as you want it on your shelf")}</span>
          <input value={title} onChange={(e) => setTitle(e.target.value)} required /></label>
        <label>{tr("Original language")}
          <select value={lang} onChange={(e) => setLang(e.target.value as SourceLang)} required>
            <option value="" disabled>{tr("Choose a language")}</option>
            <option value="ja">{tr("Japanese")}</option><option value="zh">{tr("Chinese")}</option><option value="ko">{tr("Korean")}</option>
          </select></label>
        <label>{tr("Translate into")} {offered.length > 1 && <span className="hint">{tr("cannot be changed later")}</span>}
          <select value={target} onChange={(e) => setWish(e.target.value as TargetLang)}>
            {offered.map((t) => <option key={t} value={t}>{tr(TARGETS[t])}</option>)}
          </select></label>
        {p.warnings.map((w) => <p className="note" key={w}>{fromApp(w)}</p>)}
        <fieldset>
          <legend>{tr("Chapters")}</legend>
          <p className="hint">{joined([
            items.some((c) => c.leftOut) && tr("iveq has unticked pages that are not part of the story."),
            tr("Untick anything you don't need, such as adverts. It stays in the original language, and you can still translate it later."),
          ])}</p>
          <ChapterTicks items={items} skip={skip} toggle={(n) => setSkip(toggled(n))} />
        </fieldset>
        <Problem>{act.error}</Problem>
        <div className="row">
          <button className="main" disabled={act.busy || chosen === 0}>{act.busy ? tr("Adding…") : tr("Add to my books")}</button>
          <button type="button" onClick={() => go({ at: "library" })}>{tr("Cancel")}</button>
        </div>
      </form>
    </main>
  );
}
