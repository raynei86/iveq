// A new volume that continues a series: from the earlier volumes in English to an
// EPUB with the same names. Usage: node e2e/series.mjs [SCREENSHOT_DIR]
import { readFileSync } from "node:fs";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 20;
const { page, shot, see, run, call, url } = await session({
  port: PORT, name: "novel.txt", delay: 150,
  content: [1, 2, 3].map((c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 20 }, (_, p) =>
    `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n`).join("")).join(""),
  files: {
    "novel-earlier-10.txt": "Kurosaki and Kuchiki went back to the Gate. Rainfall again.\n\n".repeat(700),
    "novel-earlier-9.txt": "Kurosaki waited at the Gate with Kutsuki.\n\n".repeat(900),
  },
});
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const approved = async () => (await call("lore_list", { filter: { status: "approved", entryType: null, query: null, page: 0 } })).entries.map((e) => e.targetTerm).sort();
const same = (got, want, what) => { if (JSON.stringify(got) !== JSON.stringify(want)) throw new Error(`${what}: ${JSON.stringify(got)}`); };

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test service", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });

  await page.goto(url);
  await button("Add a book").click();
  await button("Add to my books").click();
  await see("Does this continue a series?");
  await shot("start");
  await button("Add earlier volumes").click();
  await see("Put them in reading order");
  const listed = () => page.locator(".volumes li > span").evaluateAll((all) => all.map((e) => e.firstChild.textContent.trim()));
  same(await listed(), ["novel-earlier-9", "novel-earlier-10"], "volumes are not in order");
  await button("Move novel-earlier-10 up").click();
  await page.locator(".volumes li").first().getByText("novel-earlier-10").waitFor();
  await button("Move novel-earlier-9 up").click();
  await page.locator(".volumes li").first().getByText("novel-earlier-9").waitFor();
  await see("is sent to Test service");
  await see("the 2 earlier volumes");
  await shot("volumes");
  await button("Start translating").click();
  await see(/Reading the earlier volumes, \d+% done/);
  await shot("reading");

  // The run waits for the names, and nothing has been approved or translated.
  await see("The earlier volumes have been read");
  await shot("waiting");
  same(await approved(), [], "approved without a person");
  await button("Check the names").click();
  await see("Please check");
  await shot("names");
  const field = (term) => page.getByLabel(`English for ${term}`, { exact: true });
  same(await field("朽木").inputValue(), "Kuchiki", "the latest volume should win");
  await page.getByRole("group", { name: "Earlier translations of 朽木" }).getByRole("button", { name: /^Kutsuki/ }).click();
  same(await field("朽木").inputValue(), "Kutsuki", "the other translation was not taken");
  await field("黒崎").fill("Kurosaki-kun");
  await button("門 is not the same name").click();
  await see("Treated as a new name.");

  // Neither Enter nor leaving decides anything, and corrections are kept.
  await field("黒崎").press("Enter");
  await page.keyboard.press("Escape");
  await see("The earlier volumes have been read");
  same(await approved(), [], "something was approved without the button");

  // The Editor view shows the same names and the same step.
  await button("Editor").click();
  await button("Glossary (4 to review)").click();
  await see("Kuchiki");
  await shot("editor");
  await page.keyboard.press("Escape");
  await button("Check the names").click();
  await see("Treated as a new name.");
  same(await field("朽木").inputValue(), "Kutsuki", "a correction was lost");
  await page.keyboard.press("Escape");
  await button("Reader").click();
  await page.locator(".reader:not(.editor)").waitFor();
  await button("Check the names").click();
  const recap = page.getByLabel(/^The story so far/);
  if (!(await recap.inputValue()).startsWith("Earlier")) throw new Error("no recap");
  await recap.fill("Kurosaki lost his umbrella in volume 10.");
  await shot("decided");
  await button("Use 3 names and continue").click();
  await see("The first chapter is ready to read");
  const names = await approved();
  if (!names.includes("Kurosaki-kun") || !names.includes("Kutsuki") || names.includes("Gate")) throw new Error(`wrong names: ${names}`);
  same((await call("summary_get", { chapterId: "ch00" })).storySoFar, "Kurosaki lost his umbrella in volume 10.", "the recap was not kept");
  same((await call("series_get")).names, [], "names left");
  await shot("translated");

  await page.getByRole("button", { name: /^Continue/ }).click();
  await see("Finished.");
  await button("Save as EPUB").click();
  await button(/^Save (the book|with)/).click();
  await see("Saved to");
  const file = (await page.getByText("Saved to").innerText()).replace("Saved to ", "");
  if (readFileSync(file).subarray(0, 2).toString() !== "PK") throw new Error("not an EPUB");
  console.log("series journey passed");
});
