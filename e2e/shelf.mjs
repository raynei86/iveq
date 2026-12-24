// The shelf: what is being translated, renaming, the menu, finding and sorting books,
// and 200 books at once. Usage: node e2e/shelf.mjs [SCREENSHOT_DIR]
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 150;
const chapter = (c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 20 }, (_, p) => `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。\n\n`).join("");
const { page, shot, see, run, call, url } = await session({ port: PORT, name: "novel.txt", delay: 150, content: [1, 2, 3, 4, 5, 6].map(chapter).join("") });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const card = (title) => page.locator(".shelf li").filter({ has: page.locator("strong").getByText(title, { exact: true }) });
const titles = () => page.locator(".shelf strong").allInnerTexts();
const add = async (title) => {
  const { previewId } = await call("ingest_pick_file");
  return call("ingest_commit", { previewId, options: { title, sourceLang: "ja", targetLang: "en", chapterRules: { headingPattern: null, blankLineParagraphs: null, excludedChapters: [] } } });
};
const expect = (what, got, want) => { if (JSON.stringify(got) !== JSON.stringify(want)) throw new Error(`${what}: ${JSON.stringify(got)} instead of ${JSON.stringify(want)}`); };

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });
  await add("Gate 10");
  await add("Gate 2");
  await page.goto(url);
  await card("Gate 2").locator(".book").click();
  await button("Start translating").click();
  await see("Translating the next chapters");

  // The shelf follows the run and can pause it.
  await button("Your books").click();
  await card("Gate 2").getByText(/^Translating, [1-9]\d*% done/).waitFor();
  await shot("translating");
  await card("Gate 2").getByRole("button", { name: "More for Gate 2" }).click();
  if (!await page.getByRole("menuitem", { name: "Delete" }).isDisabled()) throw new Error("a book can be deleted while it is translated");
  await page.keyboard.press("Escape");
  await card("Gate 2").getByRole("button", { name: "Pause" }).click();
  await card("Gate 2").getByText("Paused", { exact: true }).waitFor();
  if (await button("Pause").count()) throw new Error("a paused book offers to pause");

  // A new name, with the keyboard alone.
  await card("Gate 2").getByRole("button", { name: "More for Gate 2" }).focus();
  await page.keyboard.press("Enter");
  await shot("menu");
  await page.keyboard.press("Enter");
  await page.getByLabel("Name on the shelf").waitFor();
  await page.keyboard.type("Rain Gate 2");
  await page.keyboard.press("Enter");
  await card("Rain Gate 2").waitFor();
  expect("the order", await titles(), ["Rain Gate 2", "Gate 10"]);
  if (await page.getByLabel("Search your books").count()) throw new Error("two books need no search");

  // It asks before it deletes.
  let asked = 0;
  page.on("dialog", (d) => { asked += 1; void (asked === 1 ? d.dismiss() : d.accept()); });
  const remove = async () => { await card("Gate 10").getByRole("button", { name: "More for Gate 10" }).click(); await page.getByRole("menuitem", { name: "Delete" }).click(); };
  await remove();
  expect("after saying no", (await titles()).length, 2);
  await remove();
  await card("Gate 10").waitFor({ state: "detached" });

  // Many books.
  const names = Array.from({ length: 199 }, (_, i) => `Volume ${i + 1}`);
  for (const n of names) await add(n);
  const start = Date.now();
  await page.reload();
  await card("Volume 199").waitFor();
  const took = Date.now() - start;
  console.log(`200 books shown after ${took} ms`);
  if (took > 3000) throw new Error("a large shelf is slow");
  await shot("many");
  await page.getByLabel("Sort by").selectOption("title");
  expect("by title", (await titles()).slice(0, 4), ["Rain Gate 2", "Volume 1", "Volume 2", "Volume 3"]);
  await page.getByLabel("Sort by").selectOption("progress");
  expect("by progress", (await titles())[0], "Rain Gate 2");
  await page.reload();
  await card("Volume 199").waitFor();
  expect("the kept choice", await page.getByLabel("Sort by").inputValue(), "progress");
  await page.getByLabel("Search your books").fill("volume １9");
  expect("the search", (await titles()).length, 12);
  await shot("search");
  await page.getByLabel("Search your books").fill("nothing like this");
  await see("No book has this name.");
  console.log("shelf journey passed");
});
