import type { LeftOut } from "../bindings";
import type { Key } from "./i18n";

/** Why a page is not translated. */
export const LEFT_OUT: Record<LeftOut, Key> = {
  title_page: "Title page", contents: "Contents", copyright: "Copyright", credits: "Credits", author: "About the author", chosen: "Left out",
};
