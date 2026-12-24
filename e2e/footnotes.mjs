// Footnotes, marked with a real mouse in each way people try, and what the saved book
// makes of them. Usage: node e2e/footnotes.mjs [SCREENSHOT_DIR]
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 80;
const chapter = (c) => `<h1>第${c}章</h1>` + Array.from({ length: 6 }, (_, p) => `<p>黒崎は<em>第${c}の門</em>の下で${p}度目の雨やみを待っていた。</p>`).join("");
const { dir, page, shot, see, run, call, url } = await session({ port: PORT, name: "novel.html", delay: 5, content: `<html><body>${chapter(1)}${chapter(2)}</body></html>` });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const row = (n) => page.locator(`#ch01_p00${n}`);
const inRow = (n, name) => row(n).getByRole("button", { name, exact: true });
const spot = async (n, of = ".target > p") => { const b = await row(n).locator(of).first().boundingBox(); return [b.x, b.y + 14]; };
const select = async (n) => { const [x, y] = await spot(n, ".source"); await page.mouse.click(x + 5, y); await inRow(n, "Add footnote").waitFor(); };
const marked = () => page.evaluate(() => getSelection().toString());
const write = async (n, words, body) => {
  await row(n).getByText(`About “${words}”`).waitFor();
  await row(n).getByLabel("Footnote for readers").fill(body);
  await inRow(n, "Save footnote").click();
  await row(n).locator(".reader-note", { hasText: body }).waitFor();
};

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
  await button("Editor").click();
  await page.locator(".editor > nav select").last().selectOption("ch01");
  await row(2).waitFor();
  const first = async (n) => (await row(n).locator(".target > p").innerText()).split(" ")[0];

  // Marked in a passage below the selected one: the page must not move meanwhile.
  await select(2);
  const [x, y] = await spot(4);
  await page.mouse.move(x + 2, y);
  await page.mouse.down();
  await page.waitForTimeout(80);
  if ((await spot(4))[1] !== y) throw new Error("the page moved while words were being marked");
  await page.mouse.move(x + 42, y, { steps: 6 });
  await page.mouse.up();
  const dragged = (await marked()).trim();
  if (!(await first(4)).startsWith(dragged) || !dragged) throw new Error(`marked “${dragged}”`);
  await inRow(4, "Add footnote").click();
  await write(4, dragged, "From dragging.");

  // The button first, then a double click, as the hint asks.
  await select(2);
  await inRow(2, "Add footnote").click();
  await row(2).getByText("Mark the words in the translation").waitFor();
  const [a, b] = await spot(2);
  await page.mouse.dblclick(a + 15, b);
  await write(2, await first(2), "From a double click.");
  await shot("added");

  // From the text field, where a double click on the text leads. Changes are saved first.
  await select(3);
  const [c, d] = await spot(3);
  await page.mouse.click(c + 15, d);
  await row(3).locator(".cm-content").waitFor();
  await page.keyboard.press("Control+Home");
  await page.keyboard.type("Lanterns ");
  const line = await row(3).locator(".cm-line").first().boundingBox();
  await page.mouse.dblclick(line.x + 20, line.y + 12);
  await shot("field");
  await inRow(3, "Add footnote").click();
  await write(3, "Lanterns", "From the text field.");

  // The Reader view shows them too, below the passage.
  await button("Reader").click();
  await page.locator(".reader > nav ol button").first().click();
  await row(4).waitFor();
  const ref = page.getByRole("button", { name: "Footnote 3", exact: true });
  await ref.click();
  await row(4).getByRole("note").getByText("From dragging.").waitFor();
  await shot("reader");
  if (await page.getByRole("note").count() !== 1) throw new Error("more than one footnote is open");
  await ref.click();
  if (await page.getByRole("note").count()) throw new Error("the footnote did not close");
  await call("export_run", { options: { allowDraft: false, acceptAsReader: true, layoutOverride: true, chineseQuotes: null } });
  const unzip = (file) => execFileSync("unzip", ["-p", join(dir, "saved", "novel.epub"), file]).toString();
  const text = unzip("OEBPS/chapter0001.xhtml"), notes = unzip("OEBPS/iveq-notes.xhtml");
  for (const [n, body] of ["From a double click.", "From the text field.", "From dragging."].entries()) {
    if (!text.includes(`epub:type="noteref" role="doc-noteref" id="iveq-ref-${n + 1}" href="iveq-notes.xhtml#iveq-note-${n + 1}"`)) throw new Error(`no link to footnote ${n + 1}`);
    const note = notes.split("<aside ")[n + 1];
    if (!note?.startsWith(`epub:type="footnote" role="doc-footnote" id="iveq-note-${n + 1}"`) || !note.includes(body)) throw new Error(`footnote ${n + 1} is ${note}`);
  }
  console.log("footnotes journey passed");
});
