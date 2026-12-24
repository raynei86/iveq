// Files that come from outside: dropped on the window, or opened with iveq.
// Usage: node e2e/incoming.mjs [SCREENSHOT_DIR]
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 100;
const novel = (n) => [1, 2, 3].map((c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 10 }, (_, p) => `　黒崎は${n}の門の下で${p}度目の雨やみを静かに待っていた。\n\n`).join("")).join("");
const { page, shot, see, run, call, url, dir } = await session({ port: PORT, name: "novel.txt", delay: 400, content: novel(1), files: { "second.txt": novel(2), "third.txt": novel(3), "cover.png": "" } });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const tell = (path, body) => fetch(`${url}${path}`, { method: "POST", body: JSON.stringify(body) });
const come = (...names) => tell("files", names.map((n) => join(dir, n)));
const gone = (text) => page.getByText(text).first().waitFor({ state: "detached" });
const title = () => page.getByLabel("Title").inputValue();
// The app has to hear of it before the next file comes.
const heard = (act) => Promise.all([page.waitForResponse("**/call"), act()]);
const close = () => heard(() => button("Close").click());
const until = async (what, good) => { for (let i = 0; !(await good()); i++) { if (i > 80) throw new Error(`waited too long for ${what}`); await page.waitForTimeout(100); } };

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });

  // iveq was started with a file: the page finds it waiting.
  await come("novel.txt");
  await page.goto(url);
  await see("Check the book");
  if (await title() !== "novel") throw new Error("not the file iveq was started with");

  // Another file must not replace a preview that someone is working on.
  await page.getByLabel("Title").fill("My title");
  await come("second.txt");
  await see("Open “second.txt” now?");
  await shot("asks");
  if (await page.evaluate(() => document.activeElement.textContent) !== "Stay here") throw new Error("typing on would open the file");
  await heard(() => page.keyboard.press("Escape"));
  await gone("Open “second.txt” now?");
  if (await title() !== "My title") throw new Error("the preview was lost");
  await come("second.txt");
  await button("Open the file").click();
  await until("the second preview", async () => await title() === "second");
  await button("Cancel").click();

  // On the shelf, a dropped file opens at once.
  await button("Add a book").waitFor();
  await tell("over", true);
  await see("Drop it here to add it to your books");
  await shot("over");
  await tell("over", false);
  await gone("Drop it here");
  await come("novel.txt");
  await see("Check the book");
  await button("Add to my books").click();
  await button("Start translating").click();
  await see(/^Translating/);

  // Files that cannot be opened say why, and the page stays.
  await come("cover.png");
  await see("iveq opens EPUB, TXT and HTML files, and books copied from iveq.");
  await shot("wrong-kind");
  await close();
  await come("second.txt", "third.txt");
  await see("iveq opens one file at a time.");
  await close();
  writeFileSync(join(dir, "broken.epub"), "not a book");
  await come("broken.epub");
  await see("This file looks damaged or unsafe, so iveq did not open it.");
  await shot("broken");
  await close();
  await see(/^Translating/);

  // A run goes on while another book is added.
  await come("second.txt");
  await see("Check the book");
  if ((await call("job_list")).length !== 1) throw new Error("the run was stopped");
  await button("Cancel").click();
  await button(/^novel/, false).click();
  await button(/^Continue without/).click({ timeout: 20000 });
  await see("Finished.");

  // A saved copy goes on the shelf and opens.
  await call("project_save_copy");
  await come("saved/novel.iveq");
  await until("the copy", async () => (await call("library_list")).length === 2);
  await page.locator("nav h1", { hasText: "novel" }).waitFor();
  await shot("copy");
  await button("Your books").click();
  await until("both books", async () => await page.locator(".shelf li").count() === 2);
  console.log("incoming journey passed");
});
