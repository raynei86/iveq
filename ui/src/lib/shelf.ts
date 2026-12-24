import type { ProjectCard } from "../bindings";
import type { Key } from "./i18n";

export const SORTS = { opened: "Last opened", title: "Title", progress: "Progress" } as const satisfies Record<string, Key>;
export type Sort = keyof typeof SORTS;

const KEY = "shelf-sort";
export function savedSort(): Sort {
  let saved: string | null = null;
  try { saved = localStorage.getItem(KEY); } catch { /* unavailable */ }
  return saved && Object.hasOwn(SORTS, saved) ? (saved as Sort) : "opened";
}
export function saveSort(s: Sort) {
  try { localStorage.setItem(KEY, s); } catch { /* lasts until iveq closes */ }
}

/** Full-width and capital letters do not matter. */
const fold = (s: string) => s.normalize("NFKC").toLowerCase();
export const progress = (b: Pick<ProjectCard, "doneChunks" | "totalChunks">) => (b.totalChunks ? b.doneChunks / b.totalChunks : 0);

/** The list comes in the order in which the books were last opened. */
export function arrange(list: ProjectCard[], sort: Sort, query: string): ProjectCard[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  const out = list.filter((b) => { const t = fold(b.title); return words.every((w) => t.includes(w)); });
  // Volume 2 comes before volume 10.
  if (sort === "title") out.sort((a, b) => a.title.localeCompare(b.title, undefined, { numeric: true, sensitivity: "base" }));
  if (sort === "progress") out.sort((a, b) => progress(b) - progress(a));
  return out;
}
