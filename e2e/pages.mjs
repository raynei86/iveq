// A book with pages around the story: they start unticked, the translation begins with
// the first chapter, and one of them is translated after all.
// Usage: node e2e/pages.mjs [SCREENSHOT_DIR]
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 130;
const chapter = (c) => `<h1>第${c}章</h1>` + Array.from({ length: 12 }, (_, p) => `<p>黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。</p>`).join("");
const front = "<p>制作信息</p><p>作者：橘</p><p>插画：黒田</p>", back = "<h1>奥付</h1><p>2015年12月1日 発行</p><p>無断複製を禁じます。</p>";
const { page, shot, see, run, call, url, dir } = await session({ port: PORT, name: "novel.html", delay: 40, content: `<html><body>${front}${chapter(1)}${chapter(2)}${back}</body></html>` });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const check = (ok, message) => { if (!ok) throw new Error(message); };

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });
  await page.goto(url);
  await button("Add a book").click();
  await see("iveq has unticked pages that are not part of the story.");
  const ticks = await page.locator(".chapters li").evaluateAll((all) => all.map((li) => [li.querySelector("input").checked, li.querySelector("span").textContent, li.querySelector("small").textContent.split(" · ")[0]]));
  check(ticks.map((t) => t[0]).join() === "false,true,true,false", `ticks: ${JSON.stringify(ticks)}`);
  check(ticks[0][1].startsWith("制作信息") && ticks[0][2] === "Credits" && ticks[3][2] === "Copyright", `reasons: ${JSON.stringify(ticks)}`);
  const [out, kept] = await page.locator(".chapters span").evaluateAll((all) => all.slice(0, 2).map((s) => getComputedStyle(s).color));
  check(out !== kept, "chapters that are translated look like those that are not");
  await shot("import");
  await button("Add to my books").click();

  // Before the start such a page can be read, but the book comes first.
  await page.locator("nav li button").last().click();
  await see("You can translate it once the translation of the book has begun.");
  check(await button("Translate this page").count() === 0, "a page can be translated before the book");
  await button("Your books").click();
  await page.getByRole("button", { name: /novel|第1章/ }).first().click();
  await see("2 sections.");
  await button("Start translating").click();
  await button(/^Continue without/).waitFor();
  const open = await page.locator("nav li button").evaluateAll((all) => all.findIndex((b) => b.ariaCurrent));
  check(open === 1, `chapter ${open + 1} opens first`);
  await button(/^Continue without/).click();
  await see("Finished.");

  // The last page, in the Reader view: the original, and the translation on request.
  await page.locator("nav li button").last().click();
  await see("This page was left in the original language.");
  await page.locator(".passage", { hasText: "無断複製を禁じます。" }).waitFor();
  await shot("left-out");
  await button("Translate this page").click();
  await see("Translating this page…");
  // It goes on while another chapter is open.
  await page.locator("nav li button").nth(1).click();
  await page.locator("article .passage").first().waitFor();
  await page.locator("nav li button").last().click();
  await page.locator(".left-out").waitFor({ state: "detached" });
  await page.locator("article .passage").first().waitFor();
  check(!(await page.locator("article").innerText()).includes("無断複製"), "the page is still in the original language");
  await shot("translated");

  // The first page, in the Editor view.
  await button("Editor").click();
  await page.locator(".editor > nav select").last().selectOption("ch01");
  await see("This page was left in the original language.");
  await button("Translate this page").waitFor();
  await shot("editor");
  await button("Reader").click();
  await page.locator(".reader:not(.editor)").waitFor();

  // The page that is left out does not hold up the saved book.
  await button("Save as EPUB").click();
  await page.locator(".drawer").getByRole("button", { name: /^Save/ }).first().click();
  const saved = () => readdirSync(join(dir, "saved")).find((f) => f.endsWith(".epub"));
  for (let i = 0; !saved(); i++) {
    check(i < 50, "no EPUB was saved");
    await page.waitForTimeout(100);
  }
  await shot("saved");
  console.log("pages journey passed");
});
