// The whole app in Chinese: every screen is searched for forgotten English.
// Usage: node e2e/interface.mjs [SCREENSHOT_DIR]
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 60;
const chapter = (c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 12 }, (_, p) =>
  `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n`).join("");
const { page, shot, see, run, call, url } = await session({ port: PORT, name: "雨の夜.txt", delay: 5, locale: "zh-CN", content: [1, 2, 3, 4].map(chapter).join("") });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const more = async (name) => { await button("更多").click(); await page.getByRole("menuitem", { name }).click(); };
const close = () => page.locator(".drawer").getByRole("button", { name: "关闭" }).first().click();

/** Names of products, file types and keys are the same in Chinese. The last ones
 *  belong to the stand-ins for the AI service and local models. */
const SAME = /\b(iveq|EPUB|TXT|HTML|API|AI|OpenCode Go|OpenCode|DeepSeek|Ollama|OpenAI|llama\.cpp|MB|GB|gguf|English|Enter|Esc|Ctrl|Mac|Command|TA|DRM|https?:\S+|(mock|other)-model|deepseek-flash|NVIDIA GeForce RTX|Shift|Space|MIT|GitHub|Linux x86_64|Test (Small|Medium|Large)|Damaged|For tests|Name\d+)\b/g;
const forgotten = [];
async function chinese(title) {
  await shot(title);
  const found = await page.evaluate(() => {
    const out = [];
    const skip = (e) => e?.closest("[lang]:not(html), script, style, .cm-content");
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) if (!skip(walk.currentNode.parentElement)) out.push(walk.currentNode.data);
    for (const e of document.querySelectorAll("[aria-label], [title], [placeholder]")) {
      if (!skip(e)) out.push(...["aria-label", "title", "placeholder"].map((a) => e.getAttribute(a) ?? ""));
    }
    return out;
  });
  const english = found.filter((t) => /[A-Za-z]{2}/.test(t.replace(SAME, "").replace(/\/\S+/g, "")));
  if (english.length) forgotten.push(`${title}: ${[...new Set(english)].join(" | ")}`);
}

await run(async () => {
  await page.goto(url);
  await see("我的书架");
  await chinese("welcome");
  await button("翻译服务").click();
  for (const name of ["OpenCode(?! Go)", "OpenCode Go", "DeepSeek", "Ollama", "其他服务", "本地运行"]) {
    await page.getByRole("radio", { name: new RegExp(`^${name}`) }).click();
    await chinese(`service-${name.replace("(?! Go)", "")}`);
  }
  await button("检测这台电脑").click();
  await see("选择模型");
  await chinese("local-models");
  await button("返回").click();

  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });
  await page.reload();
  await button("翻译服务").click();
  await button("移除密钥").click();
  await chinese("remove-key");
  await button("返回").click();
  await button("添加书籍").click();
  // Someone who uses iveq in Chinese most likely wants to read in Chinese.
  if (await page.getByLabel(/^译成/).inputValue() !== "zh-Hans") throw new Error("Chinese is not suggested");
  await chinese("import");
  await button("加入书架").click();
  await see("翻译这本书");
  await page.getByText("一次译完整本书").click();
  await chinese("start-whole");
  await page.getByText("一次译完整本书").click();
  await chinese("start");
  await button("开始翻译").click();
  await button(/^回答 \d+ 个问题/).click();
  await chinese("questions");
  await close();
  await button("跳过问题，继续").click();
  await see("后面的章节已提前译好");
  await chinese("reader");

  const passage = page.locator(".passage.body").nth(1);
  await passage.hover();
  await passage.getByRole("button", { name: "原文与修改" }).click();
  await button("译文有问题").click();
  await page.getByRole("radio", { name: "译文生硬" }).click();
  await chinese("note");
  await button("取消").click();
  await button("外观").click();
  await chinese("appearance");
  await close();
  if (await button("存疑段落").count()) { await button("存疑段落").click(); await chinese("uncertain"); await close(); }
  await button("保存为 EPUB").click();
  await see("保存草稿");
  await chinese("draft");
  await close();
  await page.locator(".reader > nav ol button").last().click();
  await see(/译到本章|翻译本章/);
  await chinese("far-ahead");
  await button("翻译整本书").click();
  await see("已完成。");
  await button("添加章节").click();
  await see("这个文件里没有可以接在书末的新章节。");
  await chinese("add-chapters");
  await close();

  await button("编辑").click();
  await page.locator(".part .state", { hasText: "待审阅" }).first().waitFor();
  await page.locator(".pair").nth(1).click();
  await chinese("editor");
  await button("批注").click();
  await chinese("comment");
  await button("取消").click();
  await button("问 AI").click();
  await chinese("ask");
  await button("为什么这样译？").click();
  await see("Answer 1 about");
  await chinese("answer");
  await button("关闭").click();
  await button("加入术语表").click();
  await see("添加术语");
  await chinese("marked-term");
  await close();
  await button("加书签").click();
  await more("书签（1）");
  await see("移除书签");
  await chinese("bookmarks");
  await close();
  await button("全书查找").click();
  await page.getByLabel("要查找的文字").fill("雨やみを静かに");
  await see(/^在 \d+ 个段落中找到/);
  await chinese("find");
  await close();
  await button(/^术语表/).click();
  await chinese("glossary");
  await button("添加术语").click();
  await chinese("term");
  await close();
  for (const [name, title] of [["摘要", "summary"], ["批量通过", "approve"], ["键盘快捷键", "shortcuts"], ["保存为 EPUB", "waiting"]]) {
    await (title === "summary" ? button(name).click() : more(name));
    await page.locator(".drawer-body > :nth-child(2)").waitFor();
    await chinese(title);
    await close();
  }
  await button("阅读").click();
  await button("保存为 EPUB").click();
  await page.locator(".drawer").getByRole("button", { name: /^(仍然保存|保存本书)/ }).click();
  await see("已保存到");
  await chinese("saved");
  await close();
  await button("我的书架").click();
  await see("日文译简体中文");
  await chinese("shelf");
  await button("帮助").click();
  await page.locator(".answers details").evaluateAll((all) => all.forEach((d) => { d.open = true; }));
  await button("查看错误日志").click();
  await page.waitForTimeout(300);
  await chinese("help");
  await close();
  await button(/的更多操作$/).click();
  await chinese("card-menu");
  await page.getByRole("menuitem", { name: "重命名" }).click();
  await chinese("rename");
  await close();

  // Each language is offered by its own name, and the choice is kept.
  await button("English").click();
  await see("Japanese to Simplified Chinese");
  await page.reload();
  await see("Your books");
  if (await page.locator("html").getAttribute("lang") !== "en") throw new Error("the page is not marked as English");
  await button("中文").click();
  await see("我的书架");
  if (forgotten.length) throw new Error(`still in English:\n${forgotten.join("\n")}`);
  console.log("Chinese interface passed");
});
