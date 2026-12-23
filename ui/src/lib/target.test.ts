import { expect, test } from "vitest";
import { lastTarget, rememberTarget, targetsFor } from "./target";

test("a Chinese book is only offered in English", () => {
  expect(targetsFor("ja")).toEqual(["en", "zh-Hans"]);
  expect(targetsFor("ko")).toEqual(["en", "zh-Hans"]);
  expect(targetsFor("zh")).toEqual(["en"]);
});

test("the last choice is remembered, and nonsense is ignored", () => {
  localStorage.clear();
  expect(lastTarget()).toBe("en");
  rememberTarget("zh-Hans");
  expect(lastTarget()).toBe("zh-Hans");
  localStorage.setItem("target", "toString");
  expect(lastTarget()).toBe("en");
});
