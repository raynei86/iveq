import type { ProjectOverview } from "../bindings";
import { call } from "../ipc/client";

// Newer than what the page last read from the app.
const places = new Map<string, string>();

export const lastPlace = (book: string) => places.get(book);
/** The passage the person last read, if any. */
export const placeIn = (b: ProjectOverview) => places.get(b.id) ?? b.place;
export const chapterOf = (paragraph: string) => paragraph.split("_")[0]!;

export function remember(book: string, paragraph: string) {
  // Chapter 0 holds titles and contents, which nobody reads.
  if (places.get(book) === paragraph || chapterOf(paragraph) === "ch00") return;
  places.set(book, paragraph);
  // Losing the place is not worth interrupting anyone for.
  void call("place_set", { paragraphId: paragraph }).catch(() => undefined);
}
