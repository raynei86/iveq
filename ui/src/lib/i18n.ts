import { createElement, Fragment, type ReactNode, useSyncExternalStore } from "react";
import { ZH } from "./zh";
import { ZH_APP } from "./zh-app";

/** The language of the interface. Each book chooses its own language apart from this. */
export type UiLang = "en" | "zh-Hans";
/** English text is its own key, so a text without a Chinese version does not compile.
 *  "one|many" holds both English forms and is chosen by `n`. */
export type Key = keyof typeof ZH;
type Vars<T> = Record<string, T>;

const KEY = "language";
let lang: UiLang = "en";
const listeners = new Set<() => void>();

/** The saved choice, or else the first language of this computer that iveq speaks. */
export function pickLang(saved: string | null, wanted: readonly string[]): UiLang {
  if (saved === "en" || saved === "zh-Hans") return saved;
  const first = wanted.map((w) => w.toLowerCase().split("-")[0]).find((w) => w === "en" || w === "zh");
  return first === "zh" ? "zh-Hans" : "en";
}
function use(l: UiLang) {
  lang = l;
  document.documentElement.lang = l;
}
export function startLang() {
  let saved: string | null = null;
  try { saved = localStorage.getItem(KEY); } catch { /* unavailable */ }
  use(pickLang(saved, navigator.languages));
}
export function setLang(l: UiLang) {
  use(l);
  try { localStorage.setItem(KEY, l); } catch { /* lasts until iveq closes */ }
  listeners.forEach((f) => f());
}
export const currentLang = () => lang;
export const useLang = () => useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => lang);

const shown = (v: string | number) => (typeof v === "number" ? v.toLocaleString("en") : v);
const fill = (text: string, vars: Vars<string | number>) => text.replace(/\{(\w+)\}/g, (all, k: string) => (k in vars ? shown(vars[k]!) : all));
function pick(key: Key, n: unknown): string {
  if (lang === "zh-Hans") return ZH[key];
  const [one, many] = key.split("|");
  return many === undefined || n === 1 ? one! : many;
}

export const tr = (key: Key, vars: Vars<string | number> = {}) => fill(pick(key, vars.n), vars);

/** Like `tr`, for a sentence with buttons or marked words inside it. */
export function rich(key: Key, vars: Vars<ReactNode>): ReactNode {
  const parts = pick(key, vars.n).split(/\{(\w+)\}/).map((x, i) => (i % 2 ? (typeof vars[x] === "number" ? shown(vars[x]) : vars[x]) : x));
  return createElement(Fragment, null, ...parts);
}

type Part = string | false | null | undefined;
/** Whole sentences in a row. Chinese has no spaces between them. */
export const joined = (parts: Part[]) => parts.filter(Boolean).join(lang === "zh-Hans" ? "" : " ");
export const listed = (parts: Part[]) => parts.filter(Boolean).join(lang === "zh-Hans" ? "，" : ", ");
export const showDate = (iso: string) => new Date(iso).toLocaleString(lang === "zh-Hans" ? "zh-CN" : undefined);

const patterns = Object.entries(ZH_APP).filter(([k]) => k.includes("{")).map(([k, zh]) => {
  const names: string[] = [];
  const source = k.split(/\{(\w+)\}/).map((x, i) => (i % 2 ? (names.push(x), "(.*)") : x.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))).join("");
  return { match: new RegExp(`^${source}$`, "su"), names, zh };
});

/** Text the app core wrote. It is always English there, so stored books, logs and
 *  prompts do not depend on who looks at them. Unknown text is shown as it is. */
export function fromApp(text: string): string {
  if (lang === "en") return text;
  if (Object.hasOwn(ZH_APP, text)) return ZH_APP[text]!;
  for (const { match, names, zh } of patterns) {
    const m = match.exec(text);
    // Only these hold more text of the app; the others are names, titles and numbers.
    if (m) return fill(zh, Object.fromEntries(names.map((n, i) => [n, ["what", "new", "old"].includes(n) ? m[i + 1]!.split("; ").map(fromApp).join("；") : m[i + 1]!])));
  }
  return text;
}
