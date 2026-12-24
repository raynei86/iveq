// Reading in the app: illustrations, coming back to the same passage, and how the
// text looks. Usage: node e2e/reading.mjs [SCREENSHOT_DIR]
import { crc32, deflateSync } from "node:zlib";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 30;
function png(w, h, [r, g, b]) {
  const part = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(w, 0); head.writeUInt32BE(h, 4); head.set([8, 2], 8);
  const line = Buffer.concat([Buffer.from([0]), Buffer.concat(Array(w).fill(Buffer.from([r, g, b])))]);
  return Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), part("IHDR", head), part("IDAT", deflateSync(Buffer.concat(Array(h).fill(line)))), part("IEND", Buffer.alloc(0))]);
}
const chapter = (c) => `<h1>第${c}章　雨の夜</h1>` + Array.from({ length: 24 }, (_, p) =>
  `<p>黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。</p>${p === 5 ? `<p><img src="art.png"/></p>` : ""}${p === 8 ? `<p><img src="dot.png"/></p>` : ""}`).join("");
const { page, shot, see, run, call, url } = await session({
  port: PORT, name: "novel.html", delay: 5,
  content: `<html><head><title>雨の本</title></head><body><p><img src="cover.png"/></p>${[1, 2, 3, 4, 5].map(chapter).join("")}</body></html>`,
  files: { "cover.png": png(400, 600, [60, 90, 140]), "art.png": png(600, 380, [150, 80, 60]), "dot.png": png(16, 16, [0, 0, 0]) },
});
const button = (name, exact = true) => page.getByRole("button", { name, exact });
/** The passage at the top of the page, and how far it is from the top. */
const top = () => page.evaluate(() => {
  const line = document.querySelector(".content").getBoundingClientRect().top;
  const p = [...document.querySelectorAll(".passage")].find((x) => x.getBoundingClientRect().bottom > line + 8);
  return { id: p?.id, off: Math.round((p?.getBoundingClientRect().top ?? 0) - line) };
});
const at = async (id, what) => {
  await page.locator(`#${id}`).waitFor();
  await page.waitForTimeout(500);
  const now = await top();
  if (now.id !== id || Math.abs(now.off) > 2) throw new Error(`${what}: ${JSON.stringify(now)} instead of ${id}`);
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
  await see("The next chapters are ready.");

  // The cover comes first. The dot is no illustration.
  await page.locator(".picture img").first().waitFor();
  const pictures = await page.locator(".picture").count();
  if (pictures !== 2) throw new Error(`${pictures} pictures instead of 2`);
  await shot("cover");

  // Turning to a chapter starts at its top, also after scrolling far down.
  await page.locator(".content").evaluate((e) => e.scrollTo({ top: e.scrollHeight, behavior: "instant" }));
  await button("Next chapter").click();
  await page.locator(".picture img").waitFor();
  if (await page.locator(".content").evaluate((e) => e.scrollTop) !== 0) throw new Error("the chapter did not open at its top");

  // The keys that turn pages work at once, without a click into the text.
  const pageDown = async (when) => {
    const scrolled = () => page.locator(".content").evaluate((e) => e.scrollTop);
    const start = await scrolled();
    await page.keyboard.press("PageDown");
    await page.waitForTimeout(500);
    if (await scrolled() <= start) throw new Error(`Page Down did nothing ${when}`);
  };
  await pageDown("in the next chapter");

  // Below the picture, so the place depends on the picture's size.
  const id = await page.locator(".passage").nth(14).getAttribute("id");
  await page.locator(`#${id}`).evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  await at(id, "scrolling");
  await button("Your books").click();
  await button("Continue reading").waitFor();
  await shot("shelf");
  await button("Continue reading").click();
  await at(id, "from the shelf");
  await page.reload();
  await page.locator(".book").click();
  await at(id, "after a restart");
  await pageDown("in a book just opened");
  await page.locator(`#${id}`).evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  await at(id, "after going back");
  await button("Editor").click();
  await page.locator(`#${id}.active`).waitFor();
  await button("Reader").click();
  await at(id, "back from the Editor view");

  const choose = async (name) => { await button("More").click(); await page.getByRole("menuitem", { name }).click(); };
  const lines = await page.locator(".tools").evaluate((e) => new Set([...e.children].filter((c) => c.offsetWidth).map((c) => Math.round(c.getBoundingClientRect().top))).size);
  if (lines > 1) throw new Error("the bar with the buttons wraps");

  // Finding a passage and coming back to it.
  await page.keyboard.press("Control+f");
  await page.getByLabel("Text to find").fill("朽木");
  await page.locator(".found li").first().waitFor();
  if (await page.locator(".found").getByRole("button", { name: "Edit", exact: true }).count()) throw new Error("the Reader offers to edit");
  await shot("find");
  const hit = page.locator(".found li").nth(44);
  await hit.getByRole("button", { name: "See in the text" }).click();
  await page.locator(".drawer").waitFor({ state: "detached" });
  await page.waitForTimeout(700);
  const inside = await page.evaluate(() => { const b = document.querySelector(".content").getBoundingClientRect(); return [...document.querySelectorAll(".passage")].some((x) => { const r = x.getBoundingClientRect(); return r.top >= b.top && r.bottom <= b.bottom; }); });
  if (!inside) throw new Error("the found passage is not in sight");
  await page.locator(`#${id}`).evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  await at(id, "before the bookmark");
  await page.keyboard.press("b");
  await page.locator(`#${id}.marked`).waitFor();
  await shot("bookmark");
  const title = () => page.locator("nav [aria-current=page]").innerText();
  const chapterNow = await title();
  await page.keyboard.press("]");
  await page.waitForFunction((t) => document.querySelector("nav [aria-current=page]").innerText !== t, chapterNow);
  await choose("Bookmarks (1)");
  await button("See in the text").click();
  await page.locator(`#${id}.marked`).waitFor();
  if (await title() !== chapterNow) throw new Error("the bookmark opened another chapter");
  await page.locator(".drawer").waitFor({ state: "detached" });
  await page.locator(`#${id}`).evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  await page.waitForTimeout(500);
  await page.keyboard.press("b");
  await page.locator(".passage.marked").waitFor({ state: "detached" });

  // More room: without the chapters, and with nothing but the text.
  await choose("Hide chapters");
  await page.locator("nav").waitFor({ state: "detached" });
  await at(id, "without the chapters");
  await button("Show chapters").click();
  await page.locator("nav").waitFor();
  await page.keyboard.press("F11");
  await page.locator(".bars").waitFor({ state: "detached" });
  await at(id, "in full screen");
  await shot("full-screen");
  await page.keyboard.press("Escape");
  await page.locator(".bars").waitFor();
  await at(id, "after full screen");
  await choose("Save a copy");
  await see(/Saved to .*\.iveq/);
  await shot("saved-copy");
  await page.locator(".saved-copy").getByRole("button", { name: "Close" }).click();
  await button("More").click();
  await shot("menu");
  await page.keyboard.press("End");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await see("Previous or next chapter");
  await shot("shortcuts");
  await page.keyboard.press("Escape");
  await page.locator(".drawer").waitFor({ state: "detached" });
  // Typing in the search field turns no pages and sets no bookmarks.
  await button("Find").click();
  await page.getByLabel("Text to find").fill("");
  await page.keyboard.type("b]?");
  if (await page.locator(".passage.marked").count() || await title() !== chapterNow) throw new Error("typing worked as a shortcut");
  await page.keyboard.press("Escape");
  await page.locator(".drawer").waitFor({ state: "detached" });
  await page.locator(`#${id}`).evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  await at(id, "after the search");

  const size = () => page.locator(".passage.body > p").first().evaluate((e) => parseFloat(getComputedStyle(e).fontSize));
  const before = await size();
  await button("Appearance").click();
  await button("Larger text").click();
  await button("Larger text").click();
  await page.getByText("Sepia").click();
  await page.getByText("Plain").click();
  await page.getByText("Wide").click();
  await shot("appearance");
  await page.keyboard.press("Escape");
  await at(id, "with larger text");
  if (await size() <= before) throw new Error("the text did not grow");
  await page.reload();
  await shot("sepia-shelf");
  await page.locator(".book").click();
  await page.locator(`#${id}`).waitFor();
  if (await size() <= before) throw new Error("the choice was not kept");
  if (await page.evaluate(() => document.documentElement.dataset.theme) !== "sepia") throw new Error("the colours were not kept");
  await page.waitForTimeout(400);
  await shot("sepia");
  console.log("reading journey passed");
});
