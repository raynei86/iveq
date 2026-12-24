import type { ChapterNode, LeftOut } from "../bindings";
import { type Key, tr } from "./i18n";

/** Why a page is not translated. */
export const LEFT_OUT: Record<LeftOut, Key> = {
  title_page: "Title page", contents: "Contents", copyright: "Copyright", credits: "Credits", author: "About the author", chosen: "Left out",
};

/** What a page without a title is, if iveq knows. */
const kind = (c: ChapterNode) => (c.leftOut && c.leftOut !== "chosen" ? tr(LEFT_OUT[c.leftOut]) : null);
export const chapterName = (c: ChapterNode) => c.translatedTitle ?? c.title ?? kind(c) ?? tr("Section {n}", { n: c.ordinal });
