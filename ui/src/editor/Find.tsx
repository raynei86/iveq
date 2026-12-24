import { tr } from "../lib/i18n";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { FoundPiece, TextHit } from "../bindings";
import { call } from "../ipc/client";
import { explain, useRows } from "../lib/state";
import { useTarget } from "../lib/target";
import { Drawer, Problem } from "../parts/basics";
import { drafts } from "./logic";
import { Edit } from "./Row";

interface Props { book: string; query: string; setQuery: (q: string) => void; title: (chapter: string) => string; close: () => void; show: (chapter: string, paragraph: string) => void; reading?: boolean }

/** Every place with the same line, original beside translation. While reading, nothing
 *  can be corrected here, and only translated passages can be opened. */
export function Find({ book, query, setQuery, title, close, show, reading }: Props) {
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
        {found?.hits.map((h) => <Hit key={h.paragraphId} book={book} h={h} title={title} show={show} reading={reading} gone={() => field.current?.focus()} />)}
      </ul>
      {found && found.total > found.hits.length && <p className="hint">{tr("Only the first {n} are listed. A longer text finds fewer.", { n: found.hits.length })}</p>}
    </Drawer>
  );
}

/** One place, which can be corrected without leaving the list. */
function Hit({ book, h, title, show, reading, gone }: { book: string; h: TextHit; title: Props["title"]; show: Props["show"]; reading?: boolean; gone: () => void }) {
  const lang = useTarget();
  const [editing, setEditing] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const chapter = h.paragraphId.split("_")[0]!;
  const close = () => setEditing(false);
  // Runs once the button is back on the page. Corrected text may no longer match, and then this place leaves the list.
  useEffect(() => (editing ? () => { if (button.current) button.current.focus(); else gone(); } : undefined), [editing]);
  return (
    <li>
      <div className="row small"><small>{title(chapter)}</small><span className="grow" />
        {h.translation && !editing && !reading && <button ref={button} onClick={() => setEditing(true)}>{drafts.get(book, h.paragraphId) ? tr("Continue editing") : tr("Edit")}</button>}
        {(h.translation || !reading) && <button onClick={() => show(chapter, h.paragraphId)}>{tr("See in the text")}</button>}</div>
      <p lang="und"><Pieces of={h.source} /></p>
      {editing ? <EditHere book={book} chapter={chapter} id={h.paragraphId} close={close} />
        : h.translation ? <p lang={lang}><Pieces of={h.translation} /></p> : <p className="hint">{tr("Not translated yet")}</p>}
    </li>
  );
}

function EditHere({ book, chapter, id, close }: { book: string; chapter: string; id: string; close: () => void }) {
  const rows = useRows(book, chapter);
  const p = rows.data?.flatMap((k) => k.paragraphs).find((x) => x.id === id);
  return <><Problem>{rows.error && explain(rows.error)}</Problem>{p && <Edit book={book} p={p} close={close} />}</>;
}

const Pieces = ({ of }: { of: FoundPiece[] }) => <>{of.map((p, i) => (p.found ? <mark key={i}>{p.text}</mark> : p.text))}</>;
