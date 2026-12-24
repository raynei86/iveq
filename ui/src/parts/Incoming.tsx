import { fromApp, tr } from "../lib/i18n";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Place } from "../App";
import { call } from "../ipc/client";
import { client, explain, fileTaken, forgetBook, useLive } from "../lib/state";

/** Something here would be lost by leaving: an open panel, or words in a field.
 *  The Editor view keeps the text being edited by itself. */
const inTheMiddle = () => !!document.querySelector("dialog[open]:not(.incoming)")
  || [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("textarea, input:not([type=checkbox], [type=radio])")].some((f) => f.value.trim());

/** Opens a file that was dropped on the window or opened with iveq. */
export function Incoming({ go }: { go: (p: Place) => void }) {
  const { file, over } = useLive();
  const [opening, setOpening] = useState(false);
  const [asking, setAsking] = useState(false);
  const [failed, setFailed] = useState<{ name: string; problem: string } | null>(null);
  const open = async (name: string) => {
    fileTaken();
    setAsking(false);
    setFailed(null);
    setOpening(true);
    try {
      const got = await call("file_open", {});
      // The same as going back to the shelf first. A translation goes on.
      await call("project_close", {});
      go(got.kind === "book" ? { at: "book", id: got.id } : { at: "import", preview: got.preview });
      forgetBook();
      void client.invalidateQueries({ queryKey: ["books"] });
    } catch (e) { setFailed({ name, problem: explain(e) }); } finally { setOpening(false); }
  };
  useEffect(() => {
    if (!file || file.problem || opening) return;
    if (inTheMiddle()) setAsking(true); else void open(file.name);
  }, [file, opening]);
  const decline = () => { void call("file_decline", {}); fileTaken(); setAsking(false); setFailed(null); };

  if (over) return <div className="drop-hint" role="status"><p>{tr("Drop it here to add it to your books")}</p></div>;
  if (opening) return <Box key="opening" brief><p role="status">{tr("Opening…")}</p></Box>;
  const wrong = file?.problem ? { name: file.name, problem: fromApp(file.problem) } : file ? null : failed;
  if (wrong) return (
    <Box key="wrong" title={tr("This file could not be opened")} cancel={decline}>
      {wrong.name && <p>{wrong.name}</p>}
      <p>{wrong.problem}</p>
      <div className="row"><button className="main" onClick={decline}>{tr("Close")}</button></div>
    </Box>
  );
  if (file && asking) return (
    <Box key="asking" title={tr("Open “{name}” now?", { name: file.name })} cancel={decline}>
      <p>{tr("This closes the page you are on. Anything you have typed there and not saved is lost.")}</p>
      <div className="row">
        <button className="main" onClick={() => void open(file.name)}>{tr("Open the file")}</button>
        <button data-first onClick={decline}>{tr("Stay here")}</button>
      </div>
    </Box>
  );
  return null;
}

function Box({ title, brief, cancel, children }: { title?: string; brief?: boolean; cancel?: () => void; children: ReactNode }) {
  const box = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const d = box.current!;
    if (!d.open) d.showModal();
    // Not the first button: someone may be typing when the question comes.
    d.querySelector<HTMLElement>("[data-first]")?.focus();
    // Closing it gives the focus back to where the person was.
    return () => d.close();
  }, []);
  return (
    <dialog ref={box} className={`question-box incoming${brief ? " brief" : ""}`} aria-labelledby={title && "incoming"} onCancel={(e) => { e.preventDefault(); cancel?.(); }}>
      {title && <h2 id="incoming">{title}</h2>}
      {children}
    </dialog>
  );
}
