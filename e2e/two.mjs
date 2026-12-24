// Reading one book while another is translated.
// Usage: node e2e/two.mjs [SCREENSHOT_DIR]
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 170;
const chapter = (c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 20 }, (_, p) => `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。\n\n`).join("");
const { page, shot, see, run, call, url } = await session({ port: PORT, name: "novel.txt", delay: 150, content: Array.from({ length: 14 }, (_, i) => i + 1).map(chapter).join("") });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const card = (title) => page.locator(".shelf li").filter({ has: page.locator("strong").getByText(title, { exact: true }) });
const start = async () => {
  await page.getByText("Translate the whole book without waiting for me").click();
  await button("Start translating").click();
};

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });
  const ids = {};
  for (const title of ["Read", "Busy"]) {
    const { previewId } = await call("ingest_pick_file");
    ids[title] = await call("ingest_commit", { previewId, options: { title, sourceLang: "ja", targetLang: "en", chapterRules: { headingPattern: null, blankLineParagraphs: null, excludedChapters: [] } } });
  }
  await page.goto(url);

  // One book has something to read, then stops for questions.
  await card("Read").locator(".book").click();
  await button("Start translating").click();
  await page.locator(".passage").first().waitFor();
  await page.getByRole("button", { name: /^Answer \d/ }).waitFor();
  await button("Your books").click();
  await card("Read").getByText("Paused: has questions for you").waitFor();
  await card("Busy").locator(".book").click();
  await start();
  await see(/^Translating, \d+% done/);
  await button("Your books").click();

  await card("Read").locator(".book").click();
  await page.locator(".passage").first().waitFor();
  await see("iveq is translating “Busy”. It translates one book at a time.");
  await shot("reading");
  if (await page.getByText(/^Translating, \d+% done/).count()) throw new Error("the open book shows the progress of the other");
  await page.keyboard.press("b");
  await page.locator(".passage.marked").waitFor();
  await button("Editor").click();
  await page.locator(".pair").first().waitFor();
  await see("iveq is translating “Busy”. It translates one book at a time.");
  await button("Reader").click();
  await page.locator(".reader:not(.editor)").waitFor();

  // A reload finds everything as it was.
  await page.reload();
  await card("Busy").getByText(/^Translating, \d+% done/).waitFor();
  await shot("shelf");
  await card("Read").locator(".book").click();
  await button("Pause that book").click();
  await page.getByRole("button", { name: /^Answer \d/ }).waitFor();
  await button("Continue without answering").click();
  await see("Translating the next chapters");
  await button("Your books").click();
  await card("Busy").getByText("Paused", { exact: true }).waitFor();
  await card("Read").getByText(/^Translating, \d+% done/).waitFor();

  // The other way round.
  await card("Busy").locator(".book").click();
  await see("iveq is translating “Read”. It translates one book at a time.");
  await button("Pause that book").click();
  await button("Continue", true).click();
  await see(/^Translating, \d+% done/);
  // Asked to do the whole book, it never stopped for its question, which is still there at the end.
  await page.getByText(/^Finished\. 1 question about names is still open/).waitFor({ timeout: 40000 });
  await shot("open-question");
  await button("Answer 1 question").click();
  await page.locator(".drawer").waitFor();
  console.log("two books journey passed");
});
