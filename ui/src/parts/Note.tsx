import { useState } from "react";
import { currentLang, fromApp, tr } from "../lib/i18n";
import { anyForeign, useNote } from "../lib/notes";

/** What the model wrote, in the language of the interface. In a list, one switch
 *  for all of them sets `original`; elsewhere each note has its own. */
export function Note({ text, original }: { text: string; original?: boolean }) {
  const n = useNote(text);
  const [own, setOwn] = useState(false);
  if (!n.foreign) return <>{fromApp(text)}</>;
  if (n.text === null) return <span lang="und">{text}</span>;
  const shown = (original ?? own) ? <span lang="und">{text}</span> : n.text;
  return <>{shown}{original === undefined && <> <button type="button" className="link" onClick={() => setOwn(!own)}>{own ? tr("Show translation") : tr("Show original")}</button></>}</>;
}

/** The switch for a list of notes. Not shown if nothing in it is translated. */
export function Originals({ of, on, set }: { of: (string | null | undefined)[]; on: boolean; set: (on: boolean) => void }) {
  return anyForeign(of) ? <button type="button" className="link" onClick={() => set(!on)}>{on ? tr("Show translated notes") : tr("Show original notes")}</button> : null;
}

/** A text the person may correct. Only the original can be, as the model reads that. */
export function Translated({ text, edit }: { text: string; edit?: () => void }) {
  const n = useNote(text);
  if (!n.foreign) return null;
  return <>
    {n.text === null ? <p lang="und">{text}</p> : <p lang={currentLang()}>{n.text}</p>}
    {n.waiting ? <p className="hint" role="status">{tr("Being translated for you…")}</p> : n.text === null && <p className="note">{tr("This could not be translated right now, so you see the original.")}</p>}
    {edit && <button type="button" onClick={edit}>{tr("Correct the original")}</button>}
  </>;
}
