import { tr } from "../lib/i18n";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { explain } from "../lib/state";

/** Runs one action at a time and shows what went wrong, if anything. */
export function useAction() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  async function run(action: () => Promise<unknown>) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try { await action(); } catch (e) { setError(explain(e)); } finally { setBusy(false); }
  }
  return { busy, error, run, setError };
}

export const Problem = ({ children }: { children: ReactNode }) =>
  children ? <p className="problem" role="alert">{children}</p> : null;

export function Drawer({ title, onClose, wide, slim, children }: { title: string; onClose: () => void; wide?: boolean; slim?: boolean; children: ReactNode }) {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = box.current!;
    if (!d.open) d.showModal();
  }, []);
  return (
    <dialog ref={box} className={`drawer${wide ? " wide" : ""}${slim ? " slim" : ""}`} aria-label={title} onClose={onClose}
      onClick={(e) => { if (e.target === box.current) box.current.close(); }}>
      <div className="drawer-body">
        <header><h2>{title}</h2><button className="quiet" onClick={() => box.current?.close()}>{tr("Close")}</button></header>
        {children}
      </div>
    </dialog>
  );
}
