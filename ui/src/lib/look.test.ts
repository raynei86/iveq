import { expect, test } from "vitest";
import { parseLook, setLook, startLook } from "./look";

test("saved choices survive, and unknown ones are replaced", () => {
  const start = parseLook(null);
  expect(start).toEqual({ theme: "system", font: "book", width: "medium", size: 100 });
  for (const bad of ["{", "3", "null", '{"theme":"toString","size":9000}']) expect(parseLook(bad)).toEqual(start);
  expect(parseLook('{"theme":"sepia","size":125,"font":"comic"}')).toEqual({ ...start, theme: "sepia", size: 125 });
  setLook({ theme: "dark", size: 140 });
  startLook();
  expect(document.documentElement.dataset.theme).toBe("dark");
  expect(document.documentElement.style.getPropertyValue("--size")).toBe("1.4");
});
