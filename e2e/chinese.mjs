// A Japanese novel into Simplified Chinese: choosing the language, reading,
// correcting, renaming and saving. Usage: node e2e/chinese.mjs [SCREENSHOT_DIR]
import { readdirSync, readFileSync } from "node:fs";
import { inflateRawSync } from "node:zlib";
import { join } from "node:path";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 50;
const chapter = (c) => `<h1>第${c}章　雨の夜</h1>` + (c === 1 ? "<p>彼は<ruby>単独<rt>ソロ</rt></ruby>で門の下に立ち、静かに待っていた。</p>" : "") + Array.from({ length: 12 }, (_, p) =>
  `<p>黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。</p>`).join("");
const { page, shot, see, run, call, url, dir } = await session({ port: PORT, name: "novel.html", delay: 5, content: [1, 2].map(chapter).join(""),
  files: { "novel-earlier-1.txt": "黑崎和久木在大门下等着，雨幕没有停。\n\n".repeat(60), "novel-earlier-2.txt": "黑崎对朽木说：“我们回大门去吧。”\n\n".repeat(60) } });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const into = () => page.getByLabel(/^Translate into/);

/** Every file in a zip whose name matches, as text. */
function unzip(bytes, match) {
  const out = [];
  let at = bytes.readUInt32LE(bytes.length - 6);
  while (bytes.readUInt32LE(at) === 0x02014b50) {
    const [method, size, name, extra, comment, start] = [bytes.readUInt16LE(at + 10), bytes.readUInt32LE(at + 20), bytes.readUInt16LE(at + 28), bytes.readUInt16LE(at + 30), bytes.readUInt16LE(at + 32), bytes.readUInt32LE(at + 42)];
    if (match.test(bytes.toString("utf8", at + 46, at + 46 + name))) {
      const from = start + 30 + bytes.readUInt16LE(start + 26) + bytes.readUInt16LE(start + 28);
      const data = bytes.subarray(from, from + size);
      out.push((method === 8 ? inflateRawSync(data) : data).toString());
    }
    at += 46 + name + extra + comment;
  }
  return out;
}

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });
  await page.goto(url);
  await button("Add a book").click();

  // English unless chosen otherwise, and nothing but English for a Chinese book.
  if (await into().inputValue() !== "en") throw new Error("English is not the default");
  await into().selectOption("zh-Hans");
  await page.getByLabel("Original language").selectOption("zh");
  if (await into().locator("option").count() !== 1 || await into().inputValue() !== "en") throw new Error("Chinese is offered for a Chinese book");
  await page.getByLabel("Original language").selectOption("ja");
  if (await into().inputValue() !== "zh-Hans") throw new Error("the choice was lost");
  await shot("import");
  await button("Add to my books").click();
  await button("Start translating").waitFor();
  // Earlier volumes in Chinese give their names to this one.
  await see("Add the earlier volumes in Simplified Chinese");
  await button("Add earlier volumes").click();
  await see("Put them in reading order");
  await see(/^\d[\d,]+ characters$/);
  await shot("volumes");
  await button("Start translating").click();
  await button("Check the names").click();
  const name = page.getByLabel("Chinese for 朽木", { exact: true });
  if (await name.inputValue() !== "朽木" || await name.getAttribute("lang") !== "zh-Hans") throw new Error("the latest volume should win");
  await page.getByRole("group", { name: "Earlier translations of 朽木" }).getByRole("button", { name: /^久木/ }).waitFor();
  await shot("names");
  await button(/^Use \d+ names and continue/).click();
  await button("Continue without answering").click();
  await see("Finished.");

  if (await page.locator("article").getAttribute("lang") !== "zh-Hans") throw new Error("the text is not marked as Chinese");
  const text = await page.locator(".passage.body").nth(1).innerText();
  if (!/\p{Script=Han}/u.test(text) || /[a-z]{4}/.test(text)) throw new Error(`not Chinese: ${text}`);
  await shot("reader");

  await button("Editor").click();
  const row = page.locator(".pair").nth(1);
  await row.click();
  if (await page.locator(".target").first().getAttribute("lang") !== "zh-Hans") throw new Error("the Editor text is not marked as Chinese");
  // A reading with a meaning of its own can be changed.
  const reading = page.locator(".reading").first();
  await page.locator(".pair", { has: page.locator(".reading") }).first().click({ position: { x: 5, y: 5 } });
  await reading.getByRole("button", { name: "Change reading" }).click();
  await page.getByLabel(/^Reading above/).fill("独行侠");
  await reading.getByRole("button", { name: "Save" }).click();
  await reading.getByText("独行侠").waitFor();
  await shot("editor");

  // A note for readers: only when asked for, about marked words.
  const noted = page.locator(".pair").nth(3);
  await noted.click({ position: { x: 5, y: 5 } });
  await noted.getByRole("button", { name: "Add footnote" }).click();
  await see("Mark the words in the translation");
  const words = await noted.locator(".target > p").evaluate((p) => {
    const range = document.createRange();
    range.setStart(p.firstChild, 0);
    range.setEnd(p.firstChild, 4);
    getSelection().removeAllRanges();
    getSelection().addRange(range);
    p.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    return range.toString();
  });
  await noted.getByRole("button", { name: "Draft with AI" }).click();
  await page.waitForFunction(() => document.querySelector(".note-form textarea")?.value.startsWith("A note about"));
  if (await page.locator(".reader-note").count()) throw new Error("a draft was saved by itself");
  await noted.getByLabel("Footnote for readers").fill(`“${words}”是双关语。`);
  await shot("note-form");
  await noted.getByRole("button", { name: "Save footnote" }).click();
  await noted.locator(".reader-note").getByText("双关语").waitFor();
  await shot("note");
  await button("Your books").click();
  await see("Japanese to Simplified Chinese");
  await shot("shelf");

  // The next book starts with the same choice.
  await button("Add a book").click();
  if (await into().inputValue() !== "zh-Hans") throw new Error("the choice was not remembered");
  await button("Cancel").click();
  await page.locator(".book").click();
  await button("Reader").click();
  await page.locator(".passage ruby rt", { hasText: "独行侠" }).waitFor();
  await shot("reading-above");
  await button("Save as EPUB").click();
  // A Japanese book starts with corner brackets.
  if (!await page.getByRole("radio", { name: "「你好」" }).isChecked()) throw new Error("corner brackets are not the first choice");
  await shot("quotes");
  await page.locator(".drawer").getByRole("button", { name: /^Save/ }).first().click();
  await see("Saved to");
  const file = readdirSync(join(dir, "saved")).find((f) => f.endsWith(".epub"));
  const [opf] = unzip(readFileSync(join(dir, "saved", file)), /\.opf$/);
  if (!opf.includes(">zh-CN<")) throw new Error(`the book is not marked as Chinese: ${opf}`);
  const pages = unzip(readFileSync(join(dir, "saved", file)), /chapter\d+\.xhtml$/).join("");
  if (!pages.includes("<rt>独行侠</rt>")) throw new Error("the book does not have the reading");
  if (!/<a epub:type="noteref"[^>]*href="iveq-notes\.xhtml#iveq-note-1"/.test(pages)) throw new Error("the page does not have the number of the note");
  const [notes] = unzip(readFileSync(join(dir, "saved", file)), /iveq-notes\.xhtml$/);
  if (!notes?.includes(`「${words}」是双关语。`)) throw new Error(`the note is missing: ${notes}`);
  if (/[“”]/.test(pages)) throw new Error("the book does not have the chosen quotation marks");
  console.log("chinese journey passed");
});
