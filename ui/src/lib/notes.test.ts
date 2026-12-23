import { expect, test } from "vitest";
import { isForeign } from "./notes";

test("a note is translated only if it is in the other language", () => {
  expect(isForeign("Kirito meets Lisbeth in her shop.", "zh-Hans")).toBe(true);
  expect(isForeign("“門の下” means below the gate, not beside it.", "zh-Hans")).toBe(true);
  expect(isForeign("Kirito 在 Lisbeth 的店里定做了一把新的剑。", "zh-Hans")).toBe(false);
  expect(isForeign("历接住了从天而降的战场原黑仪。", "en")).toBe(true);
  expect(isForeign("Koyomi catches Hitagi.", "en")).toBe(false);
  for (const lang of ["en", "zh-Hans"] as const) expect(isForeign("……", lang)).toBe(false);
});
