import { useSyncExternalStore } from "react";
import { call } from "../ipc/client";
import { client, explain } from "../lib/state";

/** The question being written or answered. It lives here and not in the row, so it
 *  goes on after moving to another passage. Answers are kept with the book. */
interface Asking { marked: string | null; text: string; waiting: string | null; error: string | null }

const EMPTY: Asking = { marked: null, text: "", waiting: null, error: null };
const all = new Map<string, Asking>();
const listeners = new Set<() => void>();
const key = (book: string, paragraph: string) => `${book}:${paragraph}`;
const get = (k: string) => all.get(k) ?? EMPTY;
function set(k: string, next: Partial<Asking>) {
  all.set(k, { ...get(k), ...next });
  listeners.forEach((l) => l());
}
let stopping: string | null = null;

export const useAsking = (book: string, paragraph: string) =>
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => get(key(book, paragraph)));

export const asking = {
  /** What the next question is about; `null` is the whole passage. */
  point: (book: string, paragraph: string, marked: string | null) => set(key(book, paragraph), { marked }),
  write: (book: string, paragraph: string, text: string) => set(key(book, paragraph), { text }),
  async send(book: string, paragraph: string, question: string) {
    const k = key(book, paragraph);
    const { marked, waiting, text } = get(k);
    if (waiting || !question.trim()) return;
    set(k, { waiting: question, text: "", error: null });
    try {
      await call("passage_ask", { paragraphId: paragraph, marked, question });
      // The answer is on screen before the question stops waiting.
      await client.invalidateQueries({ queryKey: ["rows"] });
      set(k, { waiting: null });
    } catch (e) {
      // The question comes back to be sent again, unless it was asked with one click.
      set(k, { waiting: null, text: get(k).text || (text ? question : ""), error: stopping === k ? null : explain(e) });
    } finally {
      if (stopping === k) stopping = null;
    }
  },
  async stop(book: string, paragraph: string) {
    stopping = key(book, paragraph);
    await call("passage_ask_stop", {}).catch(() => undefined);
  },
};
