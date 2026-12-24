import { expect, test } from "vitest";
import { faultOf } from "./faults";

test("a fault names places in the code but quotes nothing", () => {
  const e = new TypeError("“黒崎” is private");
  e.stack = "TypeError: “黒崎” is private\n    at x (http://tauri.localhost/assets/index-Ab1_.js:12:345)\n    at http://tauri.localhost/assets/index-Ab1_.js:9:8";
  expect(faultOf(e)).toEqual({ kind: "TypeError", places: ["index-Ab1_.js:12:345", "index-Ab1_.js:9:8"] });
  expect(faultOf("secret")).toEqual({ kind: "Error", places: [] });
});
