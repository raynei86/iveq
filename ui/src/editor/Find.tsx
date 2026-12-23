import { tr } from "../lib/i18n";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { FoundPiece } from "../bindings";
import { call } from "../ipc/client";
import { explain } from "../lib/state";
import { useTarget } from "../lib/target";
import { Drawer, Problem } from "../parts/basics";

interface Props { book: string; query: string; setQuery: (q: string) => void; title: (chapter: string) => string; close: () => void; show: (chapter: string, paragraph: string) => void }

/** Every place with the same line, original beside translation. */
export function Find({ book, query, setQuery, title, close, show }: Props) {
  const lang = useTarget();
  const field = useRef<HTMLInputElement>(null);
  const [asked, setAsked] = useState(query);
  useEffect(() => { field.current?.focus(); field.current?.select(); }, []);
  useEffect(() => {
    const t = setTimeout(() => setAsked(query), 200);
    return () => clearTimeout(t);
  }, [query]);
  // Under "rows", so it is read again whenever a passage changes.
  const list = useQuery({
    queryKey: ["rows", book, "find", asked], enabled: asked.trim() !== "", placeholderData: keepPreviousData,
    queryFn: () => call("text_find", { query: asked }),
  });
  const found = asked.trim() ? list.data : undefined;
  return (
    <Drawer wide title={tr("Find in the book")} onClose={close}>
      <p className="hint">{tr("Shows every passage with this text, in the original or the translation. Punctuation and capital letters do not matter.")}</p>
      <div className="row"><input ref={field} type="search" aria-label={tr("Text to find")} value={query} onChange={(e) => setQuery(e.target.value)}
        // By itself, Escape would first empty the field and lose the search.
        onKeyDown={(e) => { if (e.key === "Escape" && !e.nativeEvent.isComposing) { e.preventDefault(); e.currentTarget.closest("dialog")!.close(); } }} /></div>
      <Problem>{list.error && explain(list.error)}</Problem>
      {found && <p role="status">{found.total === 0 ? tr("This text is not in the book.") : tr("In {n} passage|In {n} passages", { n: found.total })}</p>}
      <ul className="found">
        {found?.hits.map((h) => {
          const chapter = h.paragraphId.split("_")[0]!;
          return (
            <li key={h.paragraphId}>
              <div className="row small spread"><small>{title(chapter)}</small><button onClick={() => show(chapter, h.paragraphId)}>{tr("See in the text")}</button></div>
              <p lang="und"><Pieces of={h.source} /></p>
              {h.translation ? <p lang={lang}><Pieces of={h.translation} /></p> : <p className="hint">{tr("Not translated yet")}</p>}
            </li>
          );
        })}
      </ul>
      {found && found.total > found.hits.length && <p className="hint">{tr("Only the first {n} are listed. A longer text finds fewer.", { n: found.hits.length })}</p>}
    </Drawer>
  );
}

const Pieces = ({ of }: { of: FoundPiece[] }) => <>{of.map((p, i) => (p.found ? <mark key={i}>{p.text}</mark> : p.text))}</>;
