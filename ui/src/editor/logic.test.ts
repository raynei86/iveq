import { expect, test } from "vitest";
import type { ChapterNode, ChunkNode, ChunkView, ParagraphView } from "../bindings";
import { drafts, earlierRow, insertion, marked, markedIn, matches, nextChapter, nextRow, partState, repairs, scopeFor, spoken, summary, withoutToken } from "./logic";

const part = (status: ChunkNode["status"], more: Partial<ChunkNode> = {}): ChunkNode =>
  ({ id: "x", ordinal: 0, status, criticState: "passed", openIssues: 0, stale: false, clean: false, ...more });
const chapter = (id: string, ...chunks: ChunkNode[]): ChapterNode => ({ id, ordinal: 1, title: null, translatedTitle: null, leftOut: null, chunks });

test("chapters are found by what is left to do", () => {
  const done = chapter("a", part("approved", { openIssues: 2 }));
  const old = chapter("b", part("translated", { stale: true }));
  const fine = chapter("c", part("translated"));
  expect([done, old, fine].map((c) => matches(c, "problems"))).toEqual([false, true, false]);
  expect([done, old, fine].map((c) => matches(c, "unapproved"))).toEqual([false, true, true]);
  expect([done, old, fine, chapter("d")].map(summary)).toEqual(["approved", "1 to check", "", "not yet"]);
  const page: ChapterNode = { ...chapter("e"), leftOut: "copyright" };
  expect([summary(page), matches(page, "all"), matches(page, "problems"), matches(page, "unapproved")]).toEqual(["left out", true, false, false]);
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

test("what to translate again is some words, a passage, or several", () => {
  const row = (id: string, source: string, text: string) => `<div class="pair" id="${id}"><p class="source">${source}</p><div class="target"><p>${text}</p><small>Your text</small></div></div>`;
  document.body.innerHTML = row("a", "雨だ。", '𠮷 the <span class="tok">italic‹</span>rain and the rain.') + row("b", "空。", "The sky.") + row("c", "門。", "The gate.");
  const text = (id: string) => document.querySelector(`#${id} .target > p`)!;
  const mark = (from: Node, a: number, to: Node, b: number) => window.getSelection()!.setBaseAndExtent(from, a, to, b);
  const whole = { passages: ["a"], words: null };
  const last = text("a").lastChild!;
  mark(last, 13, last, 17);
  expect(scopeFor("a")).toEqual({ passages: ["a"], words: { text: "rain", start: 19, end: 23 } });
  mark(text("a").firstChild!, 2, last, 2);
  expect(scopeFor("a").words, "whole words").toEqual({ text: "the rain", start: 2, end: 10 });
  expect(scopeFor("b").words, "marked elsewhere").toBeNull();
  // The end of a triple click reaches the next passage without marking anything there.
  mark(last, 0, document.querySelector("#b .source")!, 0);
  expect(scopeFor("a").words?.text).toBe("rain and the rain.");
  mark(last, 0, text("c").firstChild!, 3);
  expect(scopeFor("a")).toEqual({ passages: ["a", "b", "c"], words: null });
  mark(document.querySelector("#a .source")!.firstChild!, 0, document.querySelector("#a .source")!.firstChild!, 1);
  expect(scopeFor("a")).toEqual(whole);
  window.getSelection()!.removeAllRanges();
  expect(scopeFor("a")).toEqual(whole);
});
