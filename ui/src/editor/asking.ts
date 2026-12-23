import { useSyncExternalStore } from "react";
import type { PassageAnswer, PassageTurn } from "../bindings";
import { call } from "../ipc/client";
import { explain } from "../lib/state";

type Turn = PassageTurn & PassageAnswer;
/** The conversation about one passage. It lives here and not in the row, so an
 *  answer arrives even after moving on. It ends when iveq closes. */
export interface Thread { turns: Turn[]; marked: string | null; text: string; waiting: string | null; error: string | null }

const EMPTY: Thread = { turns: [], marked: null, text: "", waiting: null, error: null };
const threads = new Map<string, Thread>();
const listeners = new Set<() => void>();
const key = (book: string, paragraph: string) => `${book}:${paragraph}`;
const get = (k: string) => threads.get(k) ?? EMPTY;
function set(k: string, next: Partial<Thread>) {
  threads.set(k, { ...get(k), ...next });
  listeners.forEach((l) => l());
}

export const useThread = (book: string, paragraph: string) =>
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => get(key(book, paragraph)));

export const asking = {
  /** What the next question is about; `null` is the whole passage. */
  point: (book: string, paragraph: string, marked: string | null) => set(key(book, paragraph), { marked }),
  write: (book: string, paragraph: string, text: string) => set(key(book, paragraph), { text }),
  async send(book: string, paragraph: string, question: string) {
    const k = key(book, paragraph);
    const { turns, marked, waiting, text } = get(k);
    if (waiting || !question.trim()) return;
    set(k, { waiting: question, text: "", error: null });
    try {
      const earlier = turns.map((t) => ({ marked: t.marked, question: t.question, answer: t.answer }));
      const answer = await call("passage_ask", { paragraphId: paragraph, marked, question, earlier });
      set(k, { waiting: null, turns: [...get(k).turns, { marked, question, ...answer }] });
    } catch (e) {
      // The question comes back to be sent again, unless the person asked it with one click.
      const stopped = stopping === k;
      set(k, { waiting: null, text: get(k).text || (text ? question : ""), error: stopped ? null : explain(e) });
    } finally {
      if (stopping === k) stopping = null;
    }
  },
  async stop(book: string, paragraph: string) {
    stopping = key(book, paragraph);
    await call("passage_ask_stop", {}).catch(() => undefined);
  },
};
let stopping: string | null = null;
