import { expect, test } from "vitest";
import type { ProjectCard } from "../bindings";
import { arrange } from "./shelf";

const book = (title: string, doneChunks = 0, totalChunks = 10) => ({ title, doneChunks, totalChunks }) as ProjectCard;
const titles = (l: ProjectCard[]) => l.map((b) => b.title);

test("books are found and sorted without changing the list", () => {
  const list = [book("Gate 10", 5), book("Ｒain 2", 10), book("gate 2", 7), book("Empty", 0, 0)];
  expect(titles(arrange(list, "opened", ""))).toEqual(["Gate 10", "Ｒain 2", "gate 2", "Empty"]);
  expect(titles(arrange(list, "title", "gate"))).toEqual(["gate 2", "Gate 10"]);
  expect(titles(arrange(list, "progress", ""))).toEqual(["Ｒain 2", "gate 2", "Gate 10", "Empty"]);
  expect(titles(arrange(list, "opened", " 2 rain "))).toEqual(["Ｒain 2"]);
  expect(arrange(list, "opened", "nothing")).toEqual([]);
  expect(list[0]!.title).toBe("Gate 10");
});
