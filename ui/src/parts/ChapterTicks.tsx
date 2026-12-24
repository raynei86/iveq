import type { LeftOut } from "../bindings";
import { tr } from "../lib/i18n";
import { LEFT_OUT } from "../lib/leftOut";

interface Item { key: number; title: string | null; opening: string; characters: number; leftOut: LeftOut | null }

export const nameOf = (c: Pick<Item, "title" | "opening">) => c.title || c.opening || tr("Untitled section");
export const leftOutAtFirst = (items: Item[]): ReadonlySet<number> => new Set(items.filter((c) => c.leftOut).map((c) => c.key));
export const toggled = (n: number) => (s: ReadonlySet<number>): ReadonlySet<number> => { const t = new Set(s); if (!t.delete(n)) t.add(n); return t; };

/** The chapters of a file, to choose from. */
export function ChapterTicks({ items, skip, toggle }: { items: Item[]; skip: ReadonlySet<number>; toggle: (key: number) => void }) {
  return (
    <ol className="chapters">
      {items.map((c) => (
        <li key={c.key}><label>
          <input type="checkbox" checked={!skip.has(c.key)} onChange={() => toggle(c.key)} />
          <span>{nameOf(c)}</span>
          <small>{[c.leftOut && tr(LEFT_OUT[c.leftOut]), tr("{n} character|{n} characters", { n: c.characters })].filter(Boolean).join(" · ")}</small>
        </label></li>
      ))}
    </ol>
  );
}
