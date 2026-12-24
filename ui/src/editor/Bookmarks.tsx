import { tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { call } from "../ipc/client";
import { explain } from "../lib/state";
import { useTarget } from "../lib/target";
import { Drawer, Problem, useAction } from "../parts/basics";
import { refresh } from "./Row";

/** Under "rows", because the list shows text that may change. */
export const useBookmarks = (book: string) =>
  useQuery({ queryKey: ["rows", book, "bookmarks"], queryFn: () => call("bookmark_list", {}) });

interface Props { book: string; title: (chapter: string) => string; close: () => void; show: (chapter: string, paragraph: string) => void; reading?: boolean }

export function Bookmarks({ book, title, close, show, reading }: Props) {
  const lang = useTarget();
  const list = useBookmarks(book);
  const act = useAction();
  const remove = (paragraphId: string) => act.run(async () => { await call("bookmark_set", { paragraphId, on: false }); await refresh(); });
  return (
    <Drawer wide title={tr("Bookmarks")} onClose={close}>
      <Problem>{act.error ?? (list.error && explain(list.error))}</Problem>
      {list.data?.length === 0 && <p>{tr("There are no bookmarks. Press B on a passage to come back to it later.")}</p>}
      <ul className="found">
        {list.data?.map((b) => {
          const chapter = b.paragraphId.split("_")[0]!;
          return (
            <li key={b.paragraphId}>
              <div className="row small"><small>{title(chapter)}</small><span className="grow" />
                {(b.translation !== null || !reading) && <button onClick={() => show(chapter, b.paragraphId)}>{tr("See in the text")}</button>}
                <button className="quiet" disabled={act.busy} onClick={() => void remove(b.paragraphId)}>{tr("Remove bookmark")}</button></div>
              <p lang="und">{b.source}</p>
              {b.translation !== null ? <p lang={lang}>{b.translation}</p> : <p className="hint">{tr("Not translated yet")}</p>}
            </li>
          );
        })}
      </ul>
    </Drawer>
  );
}
