import { type Key, tr } from "../lib/i18n";
import type { ChapterNode, ChunkNode, ChunkStatus, ChunkView, ParagraphView, TokenIssue } from "../bindings";
import { findTokens, TOKEN } from "./tokens";

export const STATUS: Record<ChunkStatus, Key> = {
  pending: "Not translated yet", translating: "Being translated", translated: "Ready to approve",
  qa_failed_deterministic: "Needs your help", qa_flagged_llm: "Has problems", approved: "Approved",
};

export type Filter = "all" | "problems" | "unapproved";

/** Something in this part needs a person: a remark, a failed check, or an outdated term. */
export const hasProblem = (k: ChunkNode) =>
  k.status === "qa_failed_deterministic" || k.status === "qa_flagged_llm" || k.stale && k.status !== "pending" || k.openIssues > 0 && k.status !== "approved";
const isDone = (k: ChunkNode) => k.status !== "pending" && k.status !== "translating";

export function matches(c: ChapterNode, f: Filter): boolean {
  if (f === "problems") return c.chunks.some(hasProblem);
  return f === "all" || c.chunks.length === 0 || c.chunks.some((k) => k.status !== "approved");
}

export const untouched = (c: ChapterNode) => !c.chunks.some(isDone);

/** A few words beside a chapter's name. */
export function summary(c: ChapterNode): string {
  const problems = c.chunks.filter(hasProblem).length;
  if (untouched(c)) return tr("not yet");
  if (problems > 0) return tr("{n} to check", { n: problems });
  if (c.chunks.every((k) => k.status === "approved")) return tr("approved");
  return c.chunks.every(isDone) ? "" : tr("in progress");
}

/** A part's status in a list, where nothing beside it tells of comments or outdated terms. */
export const partState = (status: ChunkStatus, k: ChunkNode | null): Key =>
  k && hasProblem(k) && (status === "translated" || status === "approved") ? "To check" : STATUS[status];

export const needsPerson = (k: ChunkView, p: ParagraphView) =>
  k.status !== "approved" && (p.issues.length > 0 || p.comments.length > 0 || p.translatedText === null && k.status === "qa_failed_deterministic");

/** Where a person has to look: every open passage, or the start of a part that only as a whole needs a look. */
function stops(k: ChunkView): string[] {
  const open = k.paragraphs.filter((p) => needsPerson(k, p)).map((p) => p.id);
  const whole = k.status === "qa_failed_deterministic" || k.status === "qa_flagged_llm" || k.staleReason !== null && k.status !== "pending";
  return open.length === 0 && whole ? k.paragraphs.slice(0, 1).map((p) => p.id) : open;
}

/** The next row to look at, after `from` in this chapter. */
export function nextRow(parts: ChunkView[], from: string | null): string | null {
  const rows = parts.flatMap((k) => k.paragraphs.map((p) => p.id)), open = new Set(parts.flatMap(stops));
  return rows.slice(rows.indexOf(from ?? "") + 1).find((id) => open.has(id)) ?? null;
}

/** The first row to look at above `from`, for when nothing is left further on. */
export function earlierRow(parts: ChunkView[], from: string | null): string | null {
  const first = nextRow(parts, null), rows = parts.flatMap((k) => k.paragraphs.map((p) => p.id));
  return first !== null && rows.indexOf(first) < rows.indexOf(from ?? "") ? first : null;
}

/** The next chapter with a problem, going round to the start of the book. */
export function nextChapter(tree: ChapterNode[], from: string): string | null {
  const at = tree.findIndex((c) => c.id === from);
  return [...tree.slice(at + 1), ...tree.slice(0, Math.max(at, 0))].find((c) => c.chunks.some(hasProblem))?.id ?? null;
}

const open = (id: string) => `[[TAG_${id}]]`, close = (id: string) => `[[/TAG_${id}]]`, single = (id: string) => `[[TAG_${id}/]]`;

/** Takes every trace of one badge out of the text. */
export const withoutToken = (text: string, id: string) =>
  [open(id), close(id), single(id)].reduce((t, k) => t.split(k).join(""), text);

/** One problem at a time, with what a click can do about it. */
export function repairs(issues: TokenIssue[], text: string): { token: string; fix: "insert" | "remove" }[] {
  const out = new Map<string, "insert" | "remove">();
  for (const i of issues) {
    const present = findTokens(text).some((t) => t.id === i.token);
    out.set(i.token, i.problem === "missing" && !present ? "insert" : "remove");
  }
  return [...out].map(([token, fix]) => ({ token, fix }));
}

/** Puts a missing badge at the cursor, around the selection if it has two halves. */
export function insertion(id: string, paired: boolean, selected: string): string {
  return paired ? open(id) + selected + close(id) : selected + single(id);
}

/** The first spoken line in a passage: what someone else is most likely to repeat. */
export const spoken = (source: string) =>
  /[「『“«]([^」』”»]+)/.exec(source.replace(TOKEN, ""))?.[1]?.trim() || null;

/** The text marked with the mouse or keyboard, without formatting badges. */
export const marked = (): string | null => markedIn()?.text ?? null;

/** The same, with the side it is on. */
export function markedIn(): { text: string; source: boolean } | null {
  const s = window.getSelection();
  if (!s || s.isCollapsed || !s.rangeCount) return null;
  const range = s.getRangeAt(0).cloneRange();
  const start = range.startContainer;
  const passage = (start instanceof Element ? start : start.parentElement)?.closest(".source, .target > p, .cm-content");
  if (!passage) return null;
  // A triple click also marks the start of whatever comes next.
  if (!passage.contains(range.endContainer)) range.setEnd(passage, passage.childNodes.length);
  const copy = range.cloneContents();
  copy.querySelectorAll(".tok").forEach((t) => t.remove());
  const text = copy.textContent?.trim();
  return text ? { text, source: passage.matches(".source") } : null;
}

/** Half-finished edits outlive the window. */
interface Draft { text: string; revision: number }
const key = (book: string, paragraph: string) => `draft:${book}:${paragraph}`;
export const drafts = {
  get(book: string, paragraph: string): Draft | null {
    try { return JSON.parse(localStorage.getItem(key(book, paragraph)) ?? "null") as Draft | null; } catch { return null; }
  },
  set(book: string, paragraph: string, d: Draft) { try { localStorage.setItem(key(book, paragraph), JSON.stringify(d)); } catch { /* full or unavailable */ } },
  drop(book: string, paragraph: string) { try { localStorage.removeItem(key(book, paragraph)); } catch { /* unavailable */ } },
};
