import { useState } from "react";
import { Note, Originals } from "./Note";
import { tr } from "../lib/i18n";
import { explain, useUncertain } from "../lib/state";
import { Drawer, Problem } from "./basics";

export function Uncertain({ book, close, show }: { book: string; close: () => void; show: (chapter: string, paragraph: string) => void }) {
  const q = useUncertain(book);
  const [original, setOriginal] = useState(false);
  return (
    <Drawer title={tr("Uncertain passages")} onClose={close}>
      <p className="hint">{tr("iveq found a possible mistake here and could not settle it. Read them in the book, and use “Something's off” if one seems wrong.")}</p>
      <Problem>{q.error && explain(q.error)}</Problem>
      {q.data?.length === 0 && <p>{tr("Nothing is uncertain right now.")}</p>}
      <Originals of={q.data?.map((u) => u.reason) ?? []} on={original} set={setOriginal} />
      <ul className="plain">
        {q.data?.map((u) => (
          <li key={u.paragraphId}><button className="card" onClick={() => show(u.chapterId, u.paragraphId)}>
            <span>{u.text.length > 160 ? `${u.text.slice(0, 160)}…` : u.text}</span><small><Note text={u.reason} original={original} /></small>
          </button></li>
        ))}
      </ul>
    </Drawer>
  );
}
