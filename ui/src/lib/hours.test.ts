import { expect, test } from "vitest";
import { busy, busyHours } from "./hours";

test("busy hours are the working hours in China", () => {
  const at = (s: string) => busy(new Date(s));
  expect([at("2026-12-22T01:00:00Z"), at("2026-12-22T03:59:59Z"), at("2026-12-22T09:59:00Z")]).toEqual([true, true, true]);
  expect([at("2026-12-22T00:59:59Z"), at("2026-12-22T04:00:00Z"), at("2026-12-22T10:00:00Z")]).toEqual([false, false, false]);
  expect([at("2026-12-26T02:00:00Z"), at("2026-12-27T02:00:00Z")]).toEqual([false, false]);
  expect(Object.values(busyHours("Asia/Shanghai")).map((t) => Number.parseInt(t))).toEqual([9, 12, 2, 6]);
});
