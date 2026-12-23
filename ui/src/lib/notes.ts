import { useEffect, useSyncExternalStore } from "react";
import { call } from "../ipc/client";
import { currentLang, fromApp, type UiLang } from "./i18n";

const PER_REQUEST = 20;

/** Whether a text needs translating for this interface. Chinese notes may quote some
 *  English and the other way round, so what most of the text is made of counts. */
export function isForeign(text: string, lang: UiLang): boolean {
  const han = text.match(/\p{Script=Han}/gu)?.length ?? 0, latin = text.match(/[A-Za-z]/g)?.length ?? 0;
  if (han + latin === 0) return false;
  // A Chinese character says about as much as three letters.
  return (han * 3 >= latin) !== (lang === "zh-Hans");
}
const needs = (text: string) => fromApp(text) === text && isForeign(text, currentLang());

/** `null` where the service gave no translation. Kept while the book is open; the
 *  app keeps them for good. */
const done = new Map<string, string | null>();
let queue: { text: string; lang: UiLang }[] = [];
let sending = false, version = 0, book = 0;
const listeners = new Set<() => void>();
const changed = () => { version += 1; listeners.forEach((l) => l()); };
const key = (text: string, lang: UiLang) => `${lang} ${text}`;

function want(text: string, lang: UiLang) {
  if (done.has(key(text, lang)) || queue.some((q) => q.text === text && q.lang === lang)) return;
  queue.push({ text, lang });
  // Everything on one screen goes together.
  if (!sending) { sending = true; setTimeout(() => void send(), 50); }
}
async function send() {
  const from = book;
  while (queue.length > 0) {
    const lang = queue[0]!.lang;
    const now = queue.filter((q) => q.lang === lang).slice(0, PER_REQUEST).map((q) => q.text);
    let got: (string | null)[] = [];
    let failed = false;
    try { got = await call("notes_translate", { texts: now, into: lang }); } catch { failed = true; }
    if (from !== book) break;
    now.forEach((t, i) => done.set(key(t, lang), got[i] ?? null));
    // Whatever is wrong with the service, asking for the rest would not help.
    if (failed) queue.forEach((q) => done.set(key(q.text, q.lang), null));
    queue = failed ? [] : queue.filter((q) => q.lang !== lang || !now.includes(q.text));
    changed();
  }
  sending = false;
  if (queue.length > 0) { sending = true; void send(); }
}
/** Another book may write the same names differently. */
export function forgetNotes() { book += 1; queue = []; done.clear(); }

export type NoteText = { foreign: false } | { foreign: true; text: string | null; waiting: boolean };
/** A text the model wrote, translated if the interface is in another language. */
export function useNote(text: string): NoteText {
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => version);
  const lang = currentLang(), foreign = needs(text);
  useEffect(() => {
    if (!foreign) return;
    // Seen again after a failure: the service may work by now.
    if (done.get(key(text, lang)) === null) done.delete(key(text, lang));
    want(text, lang);
  }, [text, lang, foreign]);
  if (!foreign) return { foreign };
  const t = done.get(key(text, lang));
  return { foreign, text: t ?? null, waiting: t === undefined };
}
export const anyForeign = (texts: (string | null | undefined)[]) => texts.some((t) => !!t && needs(t));
