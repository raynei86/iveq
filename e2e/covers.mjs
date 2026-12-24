// Covers on the shelf: beside plain cards, after a restart, and for a book with
// broken pictures. Usage: node e2e/covers.mjs [SCREENSHOT_DIR]
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { png } from "./png.mjs";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 100;
const html = (body) => `<html><body>${body}<h1>第一章　雨の夜</h1><p>黒崎は門の下で雨やみを静かに待っていた。</p></body></html>`;
const { dir, page, shot, run, url, see } = await session({
  port: PORT, name: "novel.html", content: "",
  files: { "tall.png": png(700, 1000, [60, 90, 140]), "wide.png": png(600, 380, [150, 80, 60]), "broken.png": png(400, 600, [0, 0, 0]).subarray(0, 60) },
});
const button = (name) => page.getByRole("button", { name, exact: true });
const card = (title) => page.locator(".shelf li", { hasText: title });
const add = async (title, body) => {
  writeFileSync(join(dir, "novel.html"), html(body));
  await button("Add a book").click();
  await page.getByLabel(/^Title/).fill(title);
  await button("Add to my books").click();
  await button("Your books").click();
  await card(title).waitFor();
};
const box = (at) => at.evaluate((e) => { const b = e.getBoundingClientRect(); return { top: Math.round(b.top), bottom: Math.round(b.bottom), height: Math.round(b.height) }; });

await run(async () => {
  await page.goto(url);
  await add("雨の本", "");
  await add("壊れた絵の本", `<p><img src="broken.png"/></p>`);
  await see("Not started");
  await page.waitForTimeout(500);
  if (await page.locator(".cover").count()) throw new Error("a cover without a picture");
  const plain = await box(card("雨の本").locator(".book"));
  if (plain.height !== 240) throw new Error(`a plain card is ${plain.height} high`);
  await shot("plain");

  await add("黒崎と長い長い雨の夜の物語、その始まりと終わりについての一冊", `<p><img src="tall.png"/></p>`);
  await add("横長の絵の本", `<p><img src="wide.png"/></p>`);
  const covers = page.locator(".cover");
  const loaded = () => page.waitForFunction(() => { const c = [...document.querySelectorAll(".cover")]; return c.length === 2 && c.every((i) => i.complete && i.naturalWidth); });
  await loaded();
  if (await covers.first().getAttribute("alt") !== "") throw new Error("the cover is not marked as decoration");
  await shot("mixed");
  // In a row, all cards begin and end together, and so do their last lines.
  const cards = await page.locator(".shelf li").evaluateAll((all) => all.map((li) => [li.querySelector(".book"), li.querySelector(".book > :last-child"), li.lastElementChild].map((e) => { const b = e.getBoundingClientRect(); return [Math.round(b.top), Math.round(b.bottom)]; }).flat().join()));
  if (new Set(cards).size !== 1) throw new Error(`cards out of line: ${cards.join(" | ")}`);

  await page.reload();
  await loaded();
  // From a book, the covers are there at once.
  await card("横長の絵の本").locator(".book").click();
  await button("Your books").click();
  await page.locator(".shelf").waitFor();
  if (await covers.count() !== 2) throw new Error("the covers were forgotten");

  page.once("dialog", (d) => d.accept());
  await card("横長の絵の本").getByRole("button", { name: /^More for/ }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await card("横長の絵の本").waitFor({ state: "detached" });
  await page.setViewportSize({ width: 560, height: 760 });
  await page.evaluate(() => { document.documentElement.dataset.theme = "dark"; });
  await shot("narrow-dark");
  console.log("covers journey passed");
});
