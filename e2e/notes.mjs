// A book in English, read by someone who uses iveq in Chinese: summaries, remarks and
// glossary notes are shown in Chinese, while the model keeps its English ones.
// Usage: node e2e/notes.mjs [SCREENSHOT_DIR]
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 70;
const chapter = (c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 12 }, (_, p) =>
  `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n`).join("");
const { page, shot, see, run, call, url } = await session({ port: PORT, name: "雨の夜.txt", delay: 5, locale: "zh-CN", content: [1, 2].map(chapter).join("") });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const drawer = page.locator(".drawer");
const close = () => drawer.getByRole("button", { name: "关闭" }).first().click();
const summary = () => call("summary_get", { chapterId: "ch01" });

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  const key = (k) => call("provider_set_key", { id: p.id, key: k, storage: "session" });
  await key("good");
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });
  await page.goto(url);
  await button("添加书籍").click();
  await page.getByLabel(/^译成/).selectOption("en");
  await button("加入书架").click();
  await button("开始翻译").click();
  await button("不回答，直接继续").click();
  await see("已完成。");

  await button("不确定的段落").click();
  await drawer.locator(".card small", { hasText: /^译文第\d+号。$/ }).first().waitFor();
  await shot("uncertain");
  await button("显示说明原文").click();
  await drawer.getByText("The meaning is reversed.").first().waitFor();
  await close();

  await button("编辑").click();
  await page.locator(".editor > nav select").last().selectOption("ch01");
  await button(/^术语表/).click();
  await drawer.locator(".terms small", { hasText: /^译文第\d+号。$/ }).first().waitFor();
  await shot("glossary");
  await close();

  // The translation is read; the original is what can be corrected.
  const before = await summary();
  await button("摘要").click();
  await drawer.getByText(/^译文第\d+号。$/).nth(1).waitFor();
  if (await drawer.locator("textarea").count()) throw new Error("the translation can be edited");
  await shot("summary");
  const digest = drawer.locator("section.stack").first();
  const old = await digest.getByText(/^译文/).innerText();
  await digest.getByRole("button", { name: "修改原文" }).click();
  const field = drawer.locator("textarea");
  if (await field.inputValue() !== before.chapterDigest) throw new Error("not the original");
  await field.fill("Kurosaki waits for the rain to stop.");
  await shot("correct");
  await button("保存").click();
  await see("已保存");
  // It stays after the summary has been loaded again.
  await page.waitForTimeout(500);
  if (!await page.getByText("已保存", { exact: true }).isVisible()) throw new Error("the confirmation disappeared");
  await button("显示译文").click();
  await page.waitForFunction((t) => { const now = document.querySelector(".drawer p[lang=zh-Hans]")?.textContent; return now?.startsWith("译文") && now !== t; }, old);
  const after = await summary();
  if (after.chapterDigest !== "Kurosaki waits for the rain to stop." || after.storySoFar !== before.storySoFar) throw new Error(`the model's text is wrong: ${JSON.stringify(after)}`);
  await close();

  // Without the service the original is still there to read.
  await key("bad");
  await call("summary_set", { chapterId: "ch01", kind: "chapter_digest", body: "Nobody can translate this." });
  await button("摘要").click();
  await see("暂时无法翻译");
  await see("Nobody can translate this.");
  await shot("unavailable");
  await close();
  await key("good");
  await button("摘要").click();
  await drawer.getByText(/^译文第\d+号。$/).nth(1).waitFor();
  await close();

  // In English nothing needs translating.
  await button("我的书架").click();
  await button("English").click();
  await page.locator(".book").click();
  await button("Summary").click();
  await page.waitForTimeout(300);
  if (await drawer.locator("textarea").first().inputValue() !== "Nobody can translate this.") throw new Error("the English summary is not shown as it is");
  console.log("notes journey passed");
});
