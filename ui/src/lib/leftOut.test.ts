import { expect, test } from "vitest";
import type { ChapterNode } from "../bindings";
import { chapterName } from "./leftOut";

test("a page without a title is called what it is", () => {
  const page: ChapterNode = { id: "ch03", ordinal: 3, title: null, translatedTitle: null, leftOut: "copyright", chunks: [] };
  expect(chapterName(page)).toBe("Copyright");
  expect(chapterName({ ...page, title: "奥付" })).toBe("奥付");
  expect(chapterName({ ...page, leftOut: "chosen" })).toBe("Section 3");
  expect(chapterName({ ...page, leftOut: null })).toBe("Section 3");
});
