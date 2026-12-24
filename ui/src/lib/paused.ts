import type { PauseReason, ProviderKind } from "../bindings";
import type { Key } from "./i18n";

/** Services that say no for a reason of their own. */
export const NO_CREDIT: Partial<Record<ProviderKind, Key>> = {
  opencode: "Your OpenCode balance is empty, or it reached a spending limit you set there. iveq uses this balance, not a Go subscription. Add balance, or choose OpenCode Go as the service.",
  opencode_go: "OpenCode Go refused this. Either you reached a usage limit of your plan, or this account has no Go subscription. Limits reset by themselves; the OpenCode website shows when.",
};

/** Why a run stopped, for the status bar and for notifications. */
export const PAUSED: Record<PauseReason, Key> = {
  user: "Paused. Everything finished so far is saved.",
  series_review: "The earlier volumes have been read. Check the names that were found, then continue.",
  questions_after_chapter_one: "The first chapter is ready to read. Answer the questions so names stay right, then continue.",
  term_review_after_chapter_one: "The first chapter is ready. Review the new terms, then continue.",
  read_ahead: "The next chapters are ready. iveq translates more as you read on.",
  key_problem: "Your API key was not accepted.",
  provider_unreachable: "The translation service stopped answering. Check your internet connection, or your local model, then continue.",
  no_credit: "Your account is out of credit, or it reached a spending limit you set with the service.",
  spending_limit: "Your spending limit for this book was reached.",
  repeated_failures: "The model keeps making mistakes it cannot fix. Another model may do better.",
  storage: "iveq could not save to your disk. Free some space, then continue.",
};
