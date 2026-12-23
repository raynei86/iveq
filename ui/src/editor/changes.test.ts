import { expect, test } from "vitest";
import { changes } from "./changes";

const show = (from: string, to: string) =>
  changes(from, to)?.map((c) => (c.kind === "same" ? c.text : c.kind === "gone" ? `[-${c.text}-]` : `[+${c.text}+]`)).join("") ?? null;

test("whole words are compared, and characters where there are no spaces", () => {
  expect(show("What a selfish man you are.", "What a willful man you are.")).toBe("What a [-selfish-][+willful+] man you are.");
  expect(show("I don't know him.", "I didn't know him.")).toBe("I [-don't-][+didn't+] know him.");
  expect(show("She smiled at the old man.", "She grinned broadly at the old man.")).toBe("She [-smiled-][+grinned broadly+] at the old man.");
  expect(show("他静静地看着天空。", "他默默地看着天空。")).toBe("他[-静静-][+默默+]地看着天空。");
  expect(show("Same.", "Same.")).toBe("Same.");
});

test("neighbouring changes are one change, and formatting marks stay whole", () => {
  expect(show("He was very tired of it all.", "He had grown tired of it all.")).toBe("He [-was very-][+had grown+] tired of it all.");
  expect(show("I'll [[TAG_01]]definitely[[/TAG_01]] return home.", "I'll [[TAG_01]]surely[[/TAG_01]] return home."))
    .toBe("I'll [[TAG_01]][-definitely-][+surely+][[/TAG_01]] return home.");
});

test("a text that is mostly new is not cut to pieces", () => {
  expect(show("The rain fell on the gate.", "Nobody had expected an answer so soon.")).toBeNull();
  expect(show("", "New.")).toBeNull();
});

test("both texts can be put together again", () => {
  const words = ["the", "rain", " ", "門", ", ", "don't", "fell", "[[TAG_02/]]", "  ", "雨"];
  let seed = 7;
  const text = () => Array.from({ length: 30 }, () => words[(seed = (seed * 1103515245 + 12345) % 2 ** 31) % words.length]).join("");
  for (let i = 0; i < 300; i++) {
    const [from, to] = [text(), text()];
    const all = changes(from, to);
    if (!all) continue;
    expect(all.filter((c) => c.kind !== "added").map((c) => c.text).join("")).toBe(from);
    expect(all.filter((c) => c.kind !== "gone").map((c) => c.text).join("")).toBe(to);
  }
});
