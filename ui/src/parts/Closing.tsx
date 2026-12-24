import { tr } from "../lib/i18n";
import { useEffect, useRef } from "react";
import { answerClose, useLive } from "../lib/state";

/** Asks before closing iveq in the middle of a run. */
export function Closing() {
  const { closing } = useLive();
  return closing ? <Question /> : null;
}

function Question() {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (!box.current!.open) box.current!.showModal(); }, []);
  return (
    <dialog ref={box} className="question-box" aria-labelledby="closing" onCancel={(e) => { e.preventDefault(); answerClose(false); }}>
      <h2 id="closing">{tr("iveq is still translating")}</h2>
      <p>{tr("If you close it, the translation stops. Everything finished so far is saved, and you can continue later.")}</p>
      <div className="row">
        <button className="main" autoFocus onClick={() => answerClose(false)}>{tr("Keep translating")}</button>
        <button onClick={() => answerClose(true)}>{tr("Close iveq")}</button>
      </div>
    </dialog>
  );
}
