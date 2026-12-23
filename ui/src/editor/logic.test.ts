import { expect, test } from "vitest";
import type { ChapterNode, ChunkNode, ChunkView, ParagraphView } from "../bindings";
import { drafts, earlierRow, insertion, marked, markedIn, matches, nextChapter, nextRow, partState, repairs, spoken, summary, withoutToken } from "./logic";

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

test("a part in the list says when it needs a look", () => {
  const state = (k: ChunkNode) => partState(k.status, k);
  expect(state(part("translated"))).toBe("Ready to approve");
  expect(state(part("translated", { openIssues: 1 }))).toBe("To check");
  expect(state(part("approved", { openIssues: 1 }))).toBe("Approved");
  expect(state(part("approved", { stale: true }))).toBe("To check");
  expect(state(part("qa_failed_deterministic", { stale: true }))).toBe("Needs your help");
  expect(state(part("pending", { stale: true }))).toBe("Not translated yet");
  expect(partState("translated", null)).toBe("Ready to approve");
});

test("the next problem can be further on, above, or a whole part", () => {
  const row = (id: string, open = false) => ({ id, issues: open ? [{}] : [], comments: [], translatedText: "x" }) as unknown as ParagraphView;
  const view = (status: ChunkView["status"], staleReason: string | null, ...paragraphs: ParagraphView[]) => ({ id: "x", status, staleReason, paragraphs }) as unknown as ChunkView;
  const parts = [
    view("translated", "lore_changed", row("a1"), row("a2")),
    view("qa_flagged_llm", "lore_changed", row("b1"), row("b2", true)),
    view("approved", null, row("c1", true)),
    view("pending", "lore_changed", row("d1")),
  ];
  expect(nextRow(parts, null)).toBe("a1");
  expect(nextRow(parts, "a1")).toBe("b2");
  expect(nextRow(parts, "b2")).toBeNull();
  expect(earlierRow(parts, "b2")).toBe("a1");
  expect(earlierRow(parts, "a1")).toBeNull();
  expect(earlierRow(parts.slice(2), "d1")).toBeNull();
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

test("what to look for comes from the marked text or the spoken line", () => {
  expect(spoken("彼は「必ず[[TAG_01]]戻る[[/TAG_01]]」と言った。「ああ」")).toBe("必ず戻る");
  expect(spoken("雨が降っていた。")).toBeNull();

  document.body.innerHTML = '<p class="source">「必ず<span class="tok">italic‹</span>戻る」と言った。</p><p id="next">Next</p>';
  const [source, next] = [document.querySelector(".source")!, document.querySelector("#next")!];
  const mark = (from: Node, a: number, to: Node, b: number) => window.getSelection()!.setBaseAndExtent(from, a, to, b);
  mark(source.firstChild!, 1, source.lastChild!, 2);
  expect(marked()).toBe("必ず戻る");
  expect(markedIn()).toEqual({ text: "必ず戻る", source: true });
  mark(source.lastChild!, 3, next, 0);
  expect(marked()).toBe("と言った。");
  mark(next, 0, next, 1);
  expect(marked()).toBeNull();
  window.getSelection()!.removeAllRanges();
  expect(marked()).toBeNull();
});
