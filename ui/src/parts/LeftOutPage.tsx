import { useIsMutating, useMutation, useQuery } from "@tanstack/react-query";
import { Fragment, useEffect, useRef } from "react";
import type { ChapterNode } from "../bindings";
import { call } from "../ipc/client";
import { tr } from "../lib/i18n";
import { chapterName } from "../lib/leftOut";
import { client, explain, useChapter } from "../lib/state";
import { Problem } from "./basics";
import { Picture } from "./Picture";

/** Shown in place of a chapter that is not translated: its original text. */
export function LeftOutPage({ book, chapter, lang, started, target, show }: { book: string; chapter: ChapterNode; lang: string; started: boolean; target: string | null; show: (c: string) => void }) {
  const q = useChapter(book, chapter.id);
  const pictures = useQuery({ queryKey: ["pictures", book, chapter.id], queryFn: () => call("chapter_pictures", { chapterId: chapter.id }) });
  // Known by its key, so it still shows after looking at another chapter meanwhile.
  const key = ["page", book, chapter.id];
  const translate = useMutation({
    mutationKey: key, networkMode: "always",
    mutationFn: () => call("page_translate", { chapterId: chapter.id }),
    onSettled: () => client.invalidateQueries(),
  });
  const busy = useIsMutating({ mutationKey: key }) > 0;
  const top = useRef<HTMLElement>(null);
  const loaded = !!q.data && !pictures.isPending;
  useEffect(() => {
    if (!loaded) return;
    const box = top.current?.closest<HTMLElement>(".content");
    if (!document.querySelector("dialog[open]")) box?.focus({ preventScroll: true });
    const spot = target && document.getElementById(target);
    if (spot) spot.scrollIntoView({ block: "center" });
    else box?.scrollTo({ top: 0, behavior: "instant" });
  }, [loaded, target]);
  if (q.error) return <Problem>{explain(q.error)}</Problem>;
  if (!q.data || !loaded) return null;
  const after = (id: string | null) => pictures.data?.filter((x) => x.after === id).map((x, i) => <Picture key={`${i}${x.file}`} book={book} p={x} />);
  const c = q.data;
  return (
    <article ref={top} aria-label={chapterName(chapter)}>
      <section className="notice left-out">
        <p>{tr("This page was left in the original language.")}</p>
        <Problem>{translate.error && explain(translate.error)}</Problem>
        {busy ? <div className="row"><p role="status">{tr("Translating this page…")}</p><button onClick={() => void call("chunk_retry_stop", {})}>{tr("Stop")}</button></div>
          : started ? <button onClick={() => translate.mutate()}>{tr("Translate this page")}</button>
            : <p className="hint">{tr("You can translate it once the translation of the book has begun.")}</p>}
      </section>
      <div lang={lang}>
        {after(null)}
        {c.paragraphs.map((p) => (
          <Fragment key={p.id}>
            <div id={p.id} className={`passage ${p.kind}`}>{p.kind === "heading" ? <h2>{p.source}</h2> : <p>{p.source}</p>}</div>
            {after(p.id)}
          </Fragment>
        ))}
      </div>
      <footer className="turn">
        {c.previousId ? <button onClick={() => show(c.previousId!)}>{tr("Previous chapter")}</button> : <span />}
        {c.nextId && <button onClick={() => show(c.nextId!)}>{tr("Next chapter")}</button>}
      </footer>
    </article>
  );
}
