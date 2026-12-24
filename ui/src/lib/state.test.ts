import { expect, test } from "vitest";
import { duration } from "../parts/LocalModels";
import { client, explain, money, whyPaused } from "./state";

test("errors become plain sentences", () => {
  expect(explain({ code: "no_credit", message: "402" })).toMatch(/out of credit/);
  expect(explain({ code: "internal", message: "Oops." })).toBe("Oops.");
  expect(explain(undefined)).toMatch(/Something went wrong/);
});

test("an empty OpenCode balance is not mistaken for a Go limit", () => {
  const empty = { code: "no_credit", message: "402" };
  expect(explain(empty, "opencode")).toMatch(/OpenCode balance is empty.*not a Go subscription/);
  expect(explain(empty, "opencode_go")).toMatch(/usage limit of your plan/);
  client.setQueryData(["providers"], [{ id: "a", kind: "opencode" }, { id: "b", kind: "deepseek" }]);
  client.setQueryData(["stages"], [{ stage: "translator", providerId: "a" }]);
  expect(explain(empty)).toBe(whyPaused("no_credit"));
  expect(whyPaused("no_credit")).toMatch(/OpenCode balance/);
  expect(explain(empty, "deepseek")).toMatch(/out of credit/);
  client.clear();
});

test("small amounts are not shown as nothing", () => {
  expect(money(0)).toBe("$0.00");
  expect(money(1200)).toBe("less than $0.01");
  expect(money(1_250_000)).toBe("$1.25");
});

test("waiting times are easy to picture", () => {
  expect(duration(0.4)).toBe("less than an hour");
  expect(duration(1.2)).toBe("about an hour");
  expect(duration(9.6)).toBe("about 10 hours");
  expect(duration(70)).toBe("about 3 days");
});
