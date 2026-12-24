import { useSyncExternalStore } from "react";
import type { MarkedWords } from "../bindings";
import { call } from "../ipc/client";
import { type Key, tr } from "../lib/i18n";
import { explain } from "../lib/state";
import type { Scope } from "./logic";

/** A passage being translated again, or the new text waiting for a decision. It lives
 *  here and not in the row, so it goes on after moving to another passage. */
interface Redoing { waiting: boolean; text: string | null; revision: number; problem: string | null; group: string[] }

const EMPTY: Redoing = { waiting: false, text: null, revision: 0, problem: null, group: [] };
const all = new Map<string, Redoing>();
const listeners = new Set<() => void>();
const key = (book: string, paragraph: string) => `${book}:${paragraph}`;
const get = (book: string, paragraph: string) => all.get(key(book, paragraph)) ?? EMPTY;
function set(book: string, paragraphs: string[], next: Partial<Redoing>) {
  for (const p of paragraphs) all.set(key(book, p), { ...EMPTY, ...next });
  listeners.forEach((l) => l());
}
let stopping = false;

export const useRedoing = (book: string, paragraph: string) =>
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => get(book, paragraph));

const SAME: Key = "The model gave no other usable text. You can say what should change and try again.";

export const redoing = {
  async send(book: string, scope: Scope, revision: number, wish: string) {
    const { passages, words } = scope;
    const marked: MarkedWords | null = words && { start: words.start, end: words.end, revision };
    stopping = false;
    set(book, passages, { waiting: true });
    try {
      const found = await call("passage_redo", { paragraphIds: passages, marked, wish });
      const group = found.map((f) => f.paragraphId);
      set(book, passages.filter((p) => !group.includes(p)), { problem: tr(SAME) });
      for (const f of found) set(book, [f.paragraphId], { text: f.text, revision: f.revision, group });
    } catch (e) {
      set(book, passages, {});
      if (!stopping) set(book, passages.slice(0, 1), { problem: explain(e) });
    }
  },
  async stop() {
    stopping = true;
    await call("chunk_retry_stop", {}).catch(() => undefined);
  },
  /** Proposals of the same request that nobody has decided on yet. */
  open: (book: string, paragraph: string) => get(book, paragraph).group.map((id) => ({ id, ...get(book, id) })).filter((r) => r.text !== null),
  drop: (book: string, paragraphs: string[]) => set(book, paragraphs, {}),
};
