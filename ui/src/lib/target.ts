import { type Key, currentLang } from "./i18n";
import { createContext, useContext } from "react";
import type { SourceLang, TargetLang } from "../bindings";

export const TARGETS: Record<TargetLang, Key> = { en: "English", "zh-Hans": "Simplified Chinese" };

/** Chinese into Chinese is no translation. */
export const targetsFor = (source: SourceLang | "") => (Object.keys(TARGETS) as TargetLang[]).filter((t) => t !== "zh-Hans" || source !== "zh");

const KEY = "target";
/** The language chosen for the last book, or else that of the interface. */
export function lastTarget(): TargetLang {
  try { const t = localStorage.getItem(KEY); if (t && Object.hasOwn(TARGETS, t)) return t as TargetLang; } catch { /* unavailable */ }
  return currentLang();
}
export function rememberTarget(t: TargetLang) {
  try { localStorage.setItem(KEY, t); } catch { /* asked again next time */ }
}

/** The language of the open book's translation, for `lang` attributes: without it,
 * some computers show Chinese text with Japanese character shapes. */
export const Target = createContext<TargetLang>("en");
export const useTarget = () => useContext(Target);
