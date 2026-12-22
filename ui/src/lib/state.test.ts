import { expect, test } from "vitest";
import { duration } from "../parts/LocalModels";
import { count, explain, money } from "./state";

test("errors become plain sentences", () => {
  expect(explain({ code: "no_credit", message: "402" })).toMatch(/out of credit/);
  expect(explain({ code: "internal", message: "Oops." })).toBe("Oops.");
  expect(explain(undefined)).toMatch(/Something went wrong/);
});

test("small amounts are not shown as nothing", () => {
  expect(money(0)).toBe("$0.00");
  expect(money(1200)).toBe("less than $0.01");
  expect(money(1_250_000)).toBe("$1.25");
  expect(count(1, "passage")).toBe("1 passage");
  expect(count(1200, "passage")).toBe("1,200 passages");
});

test("waiting times are easy to picture", () => {
  expect(duration(0.4)).toBe("less than an hour");
  expect(duration(1.2)).toBe("about an hour");
  expect(duration(9.6)).toBe("about 10 hours");
  expect(duration(70)).toBe("about 3 days");
});
