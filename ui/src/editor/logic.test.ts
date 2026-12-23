import { expect, test } from "vitest";
import type { ChapterNode, ChunkNode } from "../bindings";
import { drafts, insertion, matches, nextChapter, repairs, summary, withoutToken } from "./logic";

const part = (status: ChunkNode["status"], more: Partial<ChunkNode> = {}): ChunkNode =>
  ({ id: "x", ordinal: 0, status, criticState: "passed", openIssues: 0, stale: false, clean: false, ...more });
const chapter = (id: string, ...chunks: ChunkNode[]): ChapterNode => ({ id, ordinal: 1, title: null, translatedTitle: null, chunks });

test("chapters are found by what is left to do", () => {
  const done = chapter("a", part("approved", { openIssues: 2 }));
  const old = chapter("b", part("translated", { stale: true }));
  const fine = chapter("c", part("translated"));
  expect([done, old, fine].map((c) => matches(c, "problems"))).toEqual([false, true, false]);
  expect([done, old, fine].map((c) => matches(c, "unapproved"))).toEqual([false, true, true]);
  expect([done, old, fine, chapter("d")].map(summary)).toEqual(["approved", "1 to check", "", "not yet"]);
  expect(nextChapter([old, done, fine], "c")).toBe("b");
  expect(nextChapter([done, fine], "c")).toBeNull();
});

test("a missing badge is inserted and a damaged one taken out first", () => {
  expect(repairs([{ problem: "missing", token: "01" }], "plain")).toEqual([{ token: "01", fix: "insert" }]);
  const broken = "a [[TAG_01]]b";
  expect(repairs([{ problem: "missing", token: "01" }, { problem: "unbalanced", token: "01" }], broken)).toEqual([{ token: "01", fix: "remove" }]);
  expect(withoutToken(broken, "01")).toBe("a b");
  expect(insertion("01", true, "word")).toBe("[[TAG_01]]word[[/TAG_01]]");
  expect(insertion("02", false, "")).toBe("[[TAG_02/]]");
});

test("drafts belong to one passage of one book", () => {
  drafts.set("b1", "p", { text: "half", revision: 2 });
  expect(drafts.get("b1", "p")).toEqual({ text: "half", revision: 2 });
  expect(drafts.get("b2", "p")).toBeNull();
  drafts.drop("b1", "p");
  expect(drafts.get("b1", "p")).toBeNull();
});
