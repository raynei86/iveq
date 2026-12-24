// New chapters for a book on the shelf: picking a file, checking it, comparing a
// changed chapter, reading on and saving. Usage: node e2e/adding.mjs [SCREENSHOT_DIR]
import { readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 40;
const chapter = (c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 12 }, (_, p) =>
  `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n`).join("");
const book = (...n) => n.map(chapter).join("");
const { page, shot, see, run, call, url, dir } = await session({ port: PORT, name: "novel.txt", delay: 5, content: book(1, 2, 3) });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
// The stand-in for the file dialog always picks this one.
const file = (text) => writeFileSync(join(dir, "novel.txt"), text);

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });
  await page.goto(url);
  await button("Add a book").click();
  await button("Add to my books").click();
  await button("Start translating").click();
  await button(/^Continue without/).click();
  await see("Finished.");

  // Usually a file holds only what is new.
  file(book(4, 5));
  await button("Add chapters").click();
  await see("2 new chapters");
  await see("Your book ends with “第3章");
  await shot("new");
  await button("Add 2 chapters").click();
  await see("The next chapters are ready.");
  if (await page.locator("nav li").count() !== 5) throw new Error("the new chapters are not in the list");

  // The whole novel again, with a correction and one more chapter.
  await button("Editor").click();
  file(book(1, 2, 3, 4, 5, 6).replace("2の門の下で3度目", "2の橋の下で3度目"));
  await button("Add chapters").click();
  await see("1 new chapter");
  await see("4 chapters are already in your book.");
  await page.locator(".changes summary").click();
  await page.locator(".diff del", { hasText: "門" }).waitFor();
  await page.locator(".diff ins", { hasText: "橋" }).waitFor();
  await shot("changed");
  await button("Add 1 chapter").click();
  await page.locator(".drawer").waitFor({ state: "detached" });
  await button("Reader").click();
  await page.locator(".reader:not(.editor)").waitFor();

  // Nothing new: there is nothing to add.
  await button("Add chapters").click();
  await see("This file has no new chapters");
  await button("Close").last().click();

  // Reading on brings the rest.
  for (const n of [3, 5]) {
    await page.locator("nav li button").nth(n - 1).click();
    await page.locator(".passage").first().waitFor();
  }
  await see("Finished.");
  await button("Save as EPUB").click();
  await page.locator(".drawer").getByRole("button", { name: /^Save/ }).first().click();
  for (let i = 0; !readdirSync(join(dir, "saved")).some((f) => f.endsWith(".epub")); i++) {
    if (i > 50) throw new Error("no EPUB was saved");
    await page.waitForTimeout(100);
  }
  await shot("saved");
  console.log("adding journey passed");
});
