import { fromApp, type Key, tr } from "./i18n";
import { QueryClient, useQuery } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";
import type { AppError, ErrorCode, EventEnvelope, JobView, LocalState, PauseReason, ProjectCard, ProjectOverview, ProviderConfig, ProviderKind, StageSettings, WaitingFile } from "../bindings";
import { forgetNotes } from "./notes";
import { NO_CREDIT, PAUSED } from "./paused";
import { call, connect, desktop } from "../ipc/client";

export const client = new QueryClient({
  // The backend says when something changes, so nothing is refetched on a timer.
  defaultOptions: { queries: { staleTime: Infinity, retry: false, refetchOnWindowFocus: false } },
});

/** After leaving a book its data must go: reading it again is what opens the book. */
export function forgetBook() {
  client.removeQueries({ predicate: (q) => !["books", "cover", "providers", "stages", "local", "update", "about"].includes(String(q.queryKey[0])) });
  forgetNotes();
}

/** The update that was asked for. Kept here, so that it is seen on every screen. */
export interface Updating { phase: "downloading" | "installing" | "failed"; done: number; total: number | null; error: string | null }

/** What is running right now. Everything else is read from the backend on demand. */
interface Live { book: string | null; job: JobView | null; retryAt: string | null; reading: { done: number; total: number } | null; closing: boolean; file: WaitingFile | null; over: boolean; update: Updating | null }
let live: Live = { book: null, job: null, retryAt: null, reading: null, closing: false, file: null, over: false, update: null };
const listeners = new Set<() => void>();
function setLive(next: Partial<Live>) {
  live = { ...live, ...next };
  listeners.forEach((l) => l());
}
export const useLive = () =>
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => live);

const NONE = { job: null, retryAt: null, reading: null, other: null };
/** The run of this book. `other` is the run of another one, which has to end first. */
export function useRun(book: string) {
  const { book: running, job, retryAt, reading } = useLive();
  return !job ? NONE : running === book ? { job, retryAt, reading, other: null } : { ...NONE, other: { id: running, job } };
}

/** The name on the shelf. */
export const useTitle = (id: string | null) => useBooks().data?.find((b) => b.id === id)?.title;

const waiting = new Set<string>();
/** Many events arrive in bursts; each kind of data is refreshed once per burst. */
function refreshSoon(...keys: string[]) {
  if (waiting.size === 0) {
    setTimeout(() => {
      for (const k of waiting) void client.invalidateQueries({ queryKey: [k] });
      waiting.clear();
    }, 150);
  }
  keys.forEach((k) => waiting.add(k));
}

let last = 0;
/** Tells a person who is doing something else that a run has ended. */
function announce(book: string | null, job: JobView) {
  if (job.state === "running" || job.pauseReason === "user" || document.hasFocus()) return;
  const title = client.getQueryData<ProjectCard[]>(["books"])?.find((b) => b.id === book)?.title ?? client.getQueryData<ProjectOverview>(["book", book])?.title ?? "iveq";
  desktop("notify", { title, body: job.pauseReason ? tr(whyPaused(job.pauseReason)) : tr("The translation is finished.") });
}

/** Downloads and installs the newer version. It stays "installing" until iveq restarts. */
export async function startUpdate() {
  if (live.update && live.update.phase !== "failed") return;
  setLive({ update: { phase: "downloading", done: 0, total: null, error: null } });
  try {
    await call("update_install", {});
    setLive({ update: { ...live.update!, phase: "installing" } });
  } catch (e) {
    // The app's own words: those for the error code are about translation services.
    setLive({ update: { phase: "failed", done: 0, total: null, error: fromApp((e as AppError).message) } });
  }
}
export const forgetUpdate = () => setLive({ update: null });

export function answerClose(close: boolean) {
  setLive({ closing: false });
  desktop("close_answer", { close });
}

/** The page has dealt with the waiting file. */
export const fileTaken = () => setLive({ file: null });

export function handle({ seq, projectId, event: e }: EventEnvelope) {
  // A gap means something was missed, so read everything again.
  if (last && seq !== last + 1) void client.invalidateQueries();
  last = seq;
  // A book in the background changes nothing on the page but its run.
  const here = !projectId || !!client.getQueryState(["book", projectId]);
  const refresh = (...keys: string[]) => { if (here) refreshSoon(...keys); };
  switch (e.type) {
    case "job.state":
      announce(projectId, e.job);
      setLive({ book: projectId, job: e.job.state === "running" ? e.job : null, retryAt: null, reading: null });
      refreshSoon("books");
      refresh("series", "book", "chapter", "estimate", "uncertain", "questions", "tree", "rows");
      break;
    case "job.progress":
      if (live.job) setLive({ job: { ...live.job, done: e.done, total: e.total }, retryAt: null, reading: null });
      refresh("book", "chapter", "tree", "rows");
      break;
    case "series.progress": setLive({ reading: { done: e.done, total: e.total }, retryAt: null }); break;
    case "job.backoff": setLive({ retryAt: e.resumeAt }); break;
    case "job.usage": refresh("book"); break;
    case "chunk.changed": refresh("book", "uncertain", "chapter", "tree", "rows"); break;
    case "paragraph.changed": refresh("chapter", "rows"); break;
    case "lore.changed": refresh("terms", "series", "tree", "book", "rows"); break;
    case "summary.changed": refresh("summary", "series"); break;
    case "local.changed":
      client.setQueryData<LocalState>(["local"], (s) => s && { ...s, setup: e.setup });
      if (["ready", "stopped", "failed"].includes(e.setup.step)) refresh("local", "providers", "stages", "estimate");
      break;
    case "update.progress":
      if (live.update) setLive({ update: { ...live.update, done: e.done, total: e.total } });
      break;
    case "update.installing":
      if (live.update) setLive({ update: { ...live.update, phase: "installing" } });
      break;
    case "app.close_asked": setLive({ closing: true }); break;
    case "app.file_waiting": setLive({ file: e.file, over: false }); break;
    case "app.file_over": setLive({ over: e.over }); break;
    case "questions.changed": refresh("questions", "book"); break;
  }
}

export function start() {
  connect(handle, (s) => { last = s.seq; setLive({ book: s.runningProject, job: s.jobs[0] ?? null, file: s.waitingFile }); });
}

export const useBooks = () => useQuery({ queryKey: ["books"], queryFn: () => call("library_list", {}) });
export const useBook = (projectId: string) =>
  useQuery({ queryKey: ["book", projectId], queryFn: () => call("project_open", { projectId }) });
export const useChapter = (book: string, chapterId: string | null) =>
  useQuery({ queryKey: ["chapter", book, chapterId], enabled: !!chapterId, placeholderData: undefined, queryFn: () => call("reader_chapter", { chapterId: chapterId! }) });
/** Editor view: every chapter with its parts, and the rows of one chapter. */
export const useTree = (book: string) =>
  useQuery({ queryKey: ["tree", book], queryFn: () => call("chapter_tree", {}) });
export const useRows = (book: string, chapterId: string) =>
  useQuery({ queryKey: ["rows", book, chapterId], queryFn: () => call("chapter_view", { chapterId }) });
export const useQuestions = (book: string) =>
  useQuery({ queryKey: ["questions", book], queryFn: () => call("question_list", { state: "open" }) });
export const useUncertain = (book: string) =>
  useQuery({ queryKey: ["uncertain", book], queryFn: () => call("uncertain_list", {}) });
export const useProviders = () => useQuery({ queryKey: ["providers"], queryFn: () => call("provider_list", {}) });
export const useStages = () => useQuery({ queryKey: ["stages"], queryFn: () => call("stage_settings_get", {}) });
export const useLocal = () => useQuery({ queryKey: ["local"], queryFn: () => call("local_state", { check: false }) });
export const useEstimate = (book: string) =>
  useQuery({ queryKey: ["estimate", book], queryFn: () => call("cost_estimate", {}) });

const MESSAGES: Partial<Record<ErrorCode, Key>> = {
  key_missing: "Enter your API key first.",
  key_invalid: "The service did not accept this API key. Check that you copied all of it.",
  no_credit: "Your account is out of credit, or it reached a spending limit you set there. Add credit or raise the limit, then try again.",
  rate_limited: "The service is busy. Wait a minute, then try again.",
  provider_unreachable: "The service could not be reached. Check your internet connection.",
  provider_refusal: "The model declined to translate this passage. Another model may accept it.",
  key_store_unavailable: "This computer's password store is not available. You can keep the key until you close iveq instead.",
  drm_protected: "This book is copy-protected, so iveq cannot open it.",
  unsafe_archive: "This file looks damaged or unsafe, so iveq did not open it.",
  project_too_new: "This book was made with a newer version of iveq. Update iveq to open it.",
  revision_conflict: "This was changed in the meantime.",
  tokens_invalid: "Some formatting is missing or damaged.",
  disk_full: "Your disk is full. Free some space, then try again.",
};
/** The kind of service that translates now, if that is known already. */
function usedKind(): ProviderKind | undefined {
  const id = client.getQueryData<StageSettings[]>(["stages"])?.find((s) => s.stage === "translator")?.providerId;
  return client.getQueryData<ProviderConfig[]>(["providers"])?.find((p) => p.id === id)?.kind;
}
const noCredit = (kind = usedKind()) => kind && NO_CREDIT[kind];
export const whyPaused = (why: PauseReason): Key => (why === "no_credit" && noCredit()) || PAUSED[why];
/** `kind` is the service that was asked, if it is not the one that translates. */
export function explain(error: unknown, kind?: ProviderKind): string {
  const e = error as Partial<AppError> | undefined;
  const known = e?.code && ((e.code === "no_credit" && noCredit(kind)) || MESSAGES[e.code]);
  return known ? tr(known) : e?.message ? fromApp(e.message) : tr("Something went wrong. Please try again.");
}

export function money(micros: number): string {
  const dollars = micros / 1e6;
  if (dollars > 0 && dollars < 0.01) return tr("less than $0.01");
  return `$${dollars.toFixed(2)}`;
}
