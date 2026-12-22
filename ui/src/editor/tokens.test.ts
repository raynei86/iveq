import { cursorCharRight, deleteCharBackward } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { expect, test } from "vitest";
import { findTokens, tokenBadges } from "./tokens";

// jsdom has no layout, and the editor measures text on the next frame.
Range.prototype.getClientRects = () => [] as unknown as DOMRectList;

const DOC = "a[[TAG_01]]b[[/TAG_01]][[TAG_02/]]";
const make = () => new EditorView({ doc: DOC, extensions: tokenBadges(), parent: document.body });

test("finds only exact tokens", () => {
  expect(findTokens(DOC).map((t) => `${t.role}${t.id}`)).toEqual(["open01", "close01", "void02"]);
  expect(findTokens("[[TAG_1]] [[/TAG_01/]] [[tag_01]]")).toEqual([]);
});

test("the cursor steps over a badge and deletion removes all of it", () => {
  const v = make();
  v.dispatch({ selection: { anchor: 1 } });
  cursorCharRight(v);
  expect(v.state.selection.main.head).toBe(11);
  deleteCharBackward(v);
  expect(v.state.doc.toString()).toBe("ab[[/TAG_01]][[TAG_02/]]");
});
