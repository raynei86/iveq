import { type ReactNode, useEffect, useId, useRef, useState } from "react";

export interface Item { text: string; run: () => void; keys?: string; disabled?: boolean; why?: string }

/** A button that opens a short list of actions. Works with the arrow keys too. */
export function Menu({ label, name, quiet, items }: { label: ReactNode; name?: string; quiet?: boolean; items: (Item | false | null | undefined)[] }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const id = useId();
  useEffect(() => {
    if (!open) return;
    box.current!.querySelector<HTMLElement>("[role=menuitem]:not(:disabled)")?.focus();
    const away = (e: Event) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    document.addEventListener("pointerdown", away);
    document.addEventListener("focusin", away);
    return () => { document.removeEventListener("pointerdown", away); document.removeEventListener("focusin", away); };
  }, [open]);
  const close = () => { setOpen(false); button.current?.focus(); };
  const keys = (e: React.KeyboardEvent) => {
    if (!open) return;
    const all = [...box.current!.querySelectorAll<HTMLElement>("[role=menuitem]:not(:disabled)")];
    const at = all.indexOf(document.activeElement as HTMLElement);
    const to = ({ ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: -1 } as Record<string, number>)[e.key];
    if (e.key === "Escape") close();
    else if (e.key === "Tab") { setOpen(false); return; }
    else if (to === undefined) return;
    else all.at(to % all.length)?.focus();
    e.preventDefault();
  };
  return (
    <div className="menu" ref={box} onKeyDown={keys}>
      <button ref={button} className={quiet ? "quiet" : undefined} aria-label={name} title={name} aria-haspopup="menu" aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setOpen((o) => !o)}>{label}</button>
      {open && (
        <div role="menu" id={id}>
          {items.filter((x) => !!x).map((x) => (
            <button key={x.text} role="menuitem" tabIndex={-1} disabled={x.disabled} title={x.disabled ? x.why : undefined} onClick={() => { close(); x.run(); }}><span>{x.text}</span>{x.keys && <kbd aria-hidden="true">{x.keys}</kbd>}</button>
          ))}
        </div>
      )}
    </div>
  );
}
