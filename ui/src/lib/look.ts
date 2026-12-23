import type { Key } from "./i18n";
import { useSyncExternalStore } from "react";

export const SIZES = [80, 90, 100, 110, 125, 140, 160, 180];
export const LOOKS = {
  theme: { system: "Same as this computer", light: "Light", sepia: "Sepia", dark: "Dark" },
  font: { book: "Book", plain: "Plain" },
  width: { narrow: "Narrow", medium: "Medium", wide: "Wide" },
} as const satisfies Record<string, Record<string, Key>>;
type Choice = { [K in keyof typeof LOOKS]: keyof (typeof LOOKS)[K] };
export type Look = Choice & { size: number };

const KEY = "look";
const START: Look = { theme: "system", font: "book", width: "medium", size: 100 };

/** Reads saved choices, replacing anything unknown. */
export function parseLook(saved: string | null): Look {
  type Saved = Partial<Record<keyof Look, unknown>> | null;
  let v = null as Saved;
  try { v = JSON.parse(saved ?? "null") as Saved; } catch { /* damaged, so start over */ }
  const out = { ...START };
  if (!v || typeof v !== "object") return out;
  for (const k of ["theme", "font", "width"] as const) if (typeof v[k] === "string" && Object.hasOwn(LOOKS[k], v[k])) Object.assign(out, { [k]: v[k] });
  if (SIZES.includes(v.size as number)) out.size = v.size as number;
  return out;
}

let look = START;
const listeners = new Set<() => void>();
function apply() {
  const root = document.documentElement;
  Object.assign(root.dataset, { theme: look.theme, font: look.font, width: look.width });
  root.style.setProperty("--size", String(look.size / 100));
}

export function startLook() {
  try { look = parseLook(localStorage.getItem(KEY)); } catch { /* unavailable */ }
  apply();
}
export function setLook(change: Partial<Look>) {
  look = { ...look, ...change };
  apply();
  try { localStorage.setItem(KEY, JSON.stringify(look)); } catch { /* lasts until iveq closes */ }
  listeners.forEach((l) => l());
}
export const useLook = () => useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => look);
