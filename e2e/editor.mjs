// Takes a book from import to an approved EPUB in the Editor view without touching
// the mouse. Usage: node e2e/editor.mjs [SCREENSHOT_DIR]
import { readFileSync } from "node:fs";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 10;
// The third chapter is long enough for several parts.
const chapter = (c) => `<h1>第${c}章　雨の夜</h1>` + Array.from({ length: c === 3 ? 60 : 14 }, (_, p) =>
  `<p>黒崎は<em>第${c}の門</em>の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。</p>`).join("") + `<p>${["「必ず、戻る……」と朽木は言った。", "黒崎は『必ず戻る』という言葉を思い出した。", "雨は朝まで続いた。"][c - 1]}</p>`;
const { page, shot, see, run, call, url } = await session({
  port: PORT, name: "novel.html", content: `<html><head><title>雨の本</title></head><body>${[1, 2, 3].map(chapter).join("")}</body></html>`,
});
const key = (k) => page.keyboard.press(k);
const focused = () => page.evaluate(() => {
  const e = document.activeElement;
  const label = e.getAttribute("aria-label") ?? (e.labels?.[0]?.textContent || e.textContent);
  return { id: e.id, text: label.trim().slice(0, 200) };
});
/** Presses Tab until something with this name has the focus. */
async function reach(name, by = "Tab") {
  // Every passage with a problem adds about ten stops on the way.
  for (let i = 0; i < 400; i++) {
    const { text } = await focused();
    if (name instanceof RegExp ? name.test(text) : text === name) return;
    await key(by);
  }
  await shot("unreachable");
  throw new Error(`cannot reach "${name}" with the keyboard`);
}
const press = async (name) => { await reach(name); await key("Enter"); };
const more = async (name) => { await press("More"); await page.getByRole("menuitem", { name }).press("Enter"); };
const parts = async () => (await call("chapter_tree")).flatMap((c) => c.chunks);
const until = async (what, test) => {
  for (let i = 0; i < 100; i++) { if (await test()) return; await page.waitForTimeout(100); }
  throw new Error(`waited in vain for ${what}`);
};
const still = () => until("the page to stop scrolling", async () => {
  const at = () => page.locator(".content").evaluate((e) => e.scrollTop);
  const before = await at();
  await page.waitForTimeout(120);
  return await at() === before;
});
const approveClean = async () => {
  const lines = await page.locator(".tools").evaluate((e) => new Set([...e.children].filter((c) => c.offsetWidth).map((c) => Math.round(c.getBoundingClientRect().top))).size);
  if (lines > 1) throw new Error("the bar with the buttons wraps");
  await more("Approve clean parts");
  await see("That is no proof");
  await press(/in the whole book/);
  await see(/^Approved \d+ part/);
  await press("Done");
  await until("clean parts to be approved", async () => (await parts()).every((k) => !k.clean));
};

await run(async () => {
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "openai_compatible", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "mock-model", temperature: null, thinking: false } });

  await page.goto(url);
  await see("Read Japanese, Chinese and Korean novels in English");
  await press("Add a book");
  await see("Check the book");
  await press("Add to my books");
  await see("Translate this book");
  await press("Editor");
  await page.getByLabel("Show chapters").waitFor();
  await press("Start translating");

  // Terms are reviewed after the first chapter.
  await page.getByRole("button", { name: /^Review \d+ term/ }).waitFor();
  await shot("first-chapter");
  await press(/^Review \d+ term/);
  await see("Approved terms are used in every translation");
  await shot("glossary");
  await press("Approve");
  await see("No terms match.");
  await press("Add a term");
  await reach(/^Original/);
  await page.keyboard.type("朽木");
  await reach(/^Translation/);
  await page.keyboard.type("Kuchiki");
  await key("Enter");
  await see(/mentions? this term/);
  await shot("term-saved");
  await press("Later");
  await key("Escape");
  await press("Continue");
  await until("the end of the run", async () => (await call("job_list")).length === 0 && (await parts()).every((k) => !["pending", "translating"].includes(k.status)));

  // The glossary stays within reach at the end of a chapter.
  await page.locator(".content").evaluate((e) => e.scrollTo({ top: e.scrollHeight, behavior: "instant" }));
  if (await page.locator(".content").evaluate((e) => e.scrollTop) === 0) throw new Error("the chapter did not scroll");
  const glossary = await page.getByRole("button", { name: /^Glossary/ }).boundingBox();
  if (glossary.y < 0 || glossary.y + glossary.height > 760) throw new Error("the glossary button scrolled out of sight");
  await shot("scrolled");

  // The list beside the text leads to each part, with its heading in sight.
  const pick = page.getByLabel("Chapter", { exact: true });
  await pick.selectOption("ch03");
  await until("the third chapter", async () => (await focused()).id.startsWith("ch03"));
  const list = page.getByRole("list", { name: "Parts of this chapter" }).getByRole("button");
  const count = (await call("chapter_tree")).find((c) => c.id === "ch03").chunks.length;
  if (count < 2 || await list.count() !== count) throw new Error(`${await list.count()} of ${count} parts are listed`);
  for (const n of [count - 1, 0]) {
    await list.nth(n).click();
    const section = page.locator(".part").nth(n);
    await until("the first passage of the part to have the focus", async () => await section.locator(".pair").first().getAttribute("id") === (await focused()).id);
    await until("the part to be marked in the list", async () => await list.nth(n).getAttribute("aria-current") === "true");
    await until("the heading of the part to come into sight", async () => {
      const [h, box] = [await section.locator("h2").boundingBox(), await page.locator(".content").boundingBox()];
      return h.y >= box.y && h.y + h.height <= box.y + box.height;
    });
    await shot(`part-${n + 1}`);
  }
  await pick.selectOption("ch01");
  await until("the first chapter", async () => (await focused()).id.startsWith("ch01"));

  // Edit a passage: a badge that was deleted has to come back before saving.
  await press("Skip to the text");
  await key("ArrowDown");
  await key("ArrowDown");
  const { id } = await focused();
  const row = page.locator(`#${id}`);
  await key("Enter");
  await key("Control+a");
  await page.keyboard.type("He waited at the gate.");
  await see(/The “italic” badge is missing/);
  await shot("missing-badge");
  // The page scrolls with an animation.
  await until("the buttons for editing to come into sight", async () => {
    const box = await row.getByRole("button", { name: "Discard" }).boundingBox();
    return box.y + box.height <= 760;
  });
  await key("Enter");
  if (await row.getByText("Your text").count()) throw new Error("text without its formatting was saved");
  await press("Insert it here");
  await page.getByText(/badge is missing/).waitFor({ state: "detached" });
  // Leaving keeps the draft, also when the page is closed.
  await key("Escape");
  await row.getByText("unsaved draft").waitFor();
  await page.reload();
  await see("Your books");
  await press(/^novel/);
  await row.getByText("unsaved draft").waitFor();
  // The book opens at the passage it was left at.
  await press("Skip to the text");
  if ((await focused()).id !== id) throw new Error("the place was not kept");
  await key("Enter");
  await reach("Translation");
  await key("Enter");
  await row.getByText("Your text").waitFor();
  await shot("edited");
  await until("the focus to return to the edited passage", async () => (await focused()).id === id);
  const before = (await parts()).filter((k) => k.status === "approved").length;
  if (before !== 0) throw new Error("editing approved something");

  // A comment, then another try that leaves the edited text alone.
  await key("ArrowDown");
  const other = page.locator(`#${(await focused()).id}`);
  await key("c");
  await page.keyboard.type("Shorter, please.");
  await key("Control+Enter");
  await other.getByText("Your comment.").waitFor();
  await key("Escape");
  await until("the row to have the focus", async () => (await focused()).id.startsWith("ch"));
  await shot("comment");
  await key("r");
  await other.getByText("Your comment.").waitFor({ state: "detached" });
  await other.locator(".target > p", { hasText: "Revised." }).waitFor();
  if (!/waited at the gate/.test(await row.locator(".target").textContent())) throw new Error("the edited text was replaced");

  // A line someone repeats in another chapter: compare both places, then go there.
  await press("Skip to the text");
  await key("End");
  const said = (await focused()).id;
  await key("f");
  await see("In 2 passages");
  if (await page.getByLabel("Text to find").inputValue() !== "必ず、戻る……") throw new Error("the spoken line was not used");
  const marks = await page.locator(".found mark").allTextContents();
  if (!marks.includes("必ず、戻る") || !marks.includes("必ず戻る")) throw new Error(`marked: ${marks}`);
  await shot("find");
  await page.locator(".found li").nth(1).getByRole("button", { name: "See in the text" }).click();
  await until("the other passage", async () => { const { id } = await focused(); return id.startsWith("ch02_p") && id !== said; });
  // The last search comes back, and leads to the same passage a second time.
  const other2 = (await focused()).id;
  await key("Home");
  await key("Control+f");
  await see("In 2 passages");
  await page.locator(".found li").nth(1).getByRole("button", { name: "See in the text" }).click();
  await until("the same passage again", async () => (await focused()).id === other2);
  // Both places can be corrected without leaving the list.
  await key("Control+f");
  await see("In 2 passages");
  for (const n of [0, 1]) {
    const hit = page.locator(".found li").nth(n);
    await hit.getByRole("button", { name: "Edit" }).click();
    await hit.locator(".cm-content").waitFor();
    if (n === 0) {
      await page.keyboard.type(" draft");
      await key("Escape");
      await until("the draft to be offered again", async () => (await focused()).text === "Continue editing");
      await key("Enter");
      await hit.locator(".cm-content", { hasText: "draft" }).waitFor();
    }
    await key("Control+a");
    await page.keyboard.type("I will return.");
    if (n === 1) await shot("edit-in-find");
    await key("Enter");
    await hit.locator("p", { hasText: "I will return." }).waitFor();
    await until("the focus to return to the place", async () => (await focused()).text === "Edit");
  }
  await key("Escape");
  await page.locator(`#${other2} .target > p`, { hasText: "I will return." }).waitFor();
  await page.locator(`#${other2}`).focus();
  // A repeated line says so by itself, and leads to the same list.
  await page.locator(`#${other2}`).getByRole("button", { name: "Also in 1 other passage" }).click();
  await see("In 2 passages");
  await key("Escape");
  await until("the list to close", async () => await page.locator("dialog[open]").count() === 0);
  await shot("repeated");
  await page.locator(`#${other2}`).focus();
  // Text marked with the mouse is searched as it is.
  await page.locator(`#${other2} .source`).selectText();
  await page.locator(`#${other2}`).getByRole("button", { name: "Find in the book" }).click();
  await see("In 1 passage");
  await key("Escape");
  await until("the focus to return to the passage", async () => (await focused()).id === other2);
  await pick.selectOption("ch01");

  // Asking about marked words: the answer is kept, and its wording is used only on request.
  await press("Skip to the text");
  await key("Home");
  await key("ArrowDown");
  const asked = (await focused()).id;
  const subject = page.locator(`#${asked}`);
  await subject.locator(".source").evaluate((e) => window.getSelection().setBaseAndExtent(e.firstChild, 0, e.firstChild, 2));
  await key("q");
  await subject.getByText("About “黒崎”").waitFor();
  await page.keyboard.type("Is this a family name?");
  await key("Enter");
  await subject.getByText("Answer 1 about “黒崎”.").waitFor();
  await subject.getByLabel("Ask more").waitFor();
  await page.keyboard.type("Are you sure?");
  await key("Enter");
  await subject.getByText("Answer 2 about “黒崎”.").waitFor();
  await until("the newest answer and the field to come into sight", async () => {
    const [answer, form] = [await subject.getByText("Answer 2 about").boundingBox(), await subject.locator("form").boundingBox()];
    return answer.y >= 0 && form.y + form.height <= 760;
  });
  await shot("asked");
  if (await subject.getByText("Your text").count()) throw new Error("an answer changed the text");
  if ((await subject.locator(".turn-of").last().locator("ins").allTextContents()).join().trim() !== "Reworded.") throw new Error("the suggestion does not show what it changes");
  await subject.getByRole("button", { name: "Use this text" }).last().click();
  await subject.getByText("The passage now reads like this.").first().waitFor();
  await subject.locator(".target > p", { hasText: "Reworded." }).waitFor();
  await subject.getByLabel("Ask more").focus();
  await key("Escape");
  await until("the focus to return after asking", async () => (await focused()).id === asked);
  await subject.getByText("AI answer").waitFor();
  // Answers stay with the book, and fold away once the text is a different one.
  await page.reload();
  await see("Your books");
  await press(/^novel/);
  await subject.getByText("AI answer").waitFor();
  await press("Skip to the text");
  if ((await focused()).id !== asked) throw new Error("the place was not kept");
  await key("Enter");
  await page.keyboard.type(" More.");
  await key("Enter");
  await subject.locator(".target > p", { hasText: "More." }).waitFor();
  await subject.getByText("AI answer").waitFor({ state: "detached" });
  await until("the row to have the focus again", async () => (await focused()).id === asked);
  await key("q");
  await subject.getByText("Earlier questions (2)").waitFor();
  if (await subject.getByText("Is this a family name?").isVisible()) throw new Error("an outdated answer is in the way");
  await shot("earlier-questions");
  await subject.getByText("Earlier questions (2)").click();
  await subject.getByRole("button", { name: "Delete" }).first().click();
  await subject.getByText("Earlier questions (1)").waitFor();
  await subject.getByLabel("Your question").focus();
  await key("Escape");
  await until("the row to have the focus", async () => (await focused()).id === asked);

  // A bookmark leads back from another chapter, and is gone once removed.
  await key("b");
  await subject.getByText("Bookmarked").waitFor();
  await until("the row to keep the focus", async () => (await focused()).id === asked);
  await key("]");
  await until("the next chapter", async () => (await focused()).id.startsWith("ch02"));
  await more("Bookmarks (1)");
  await shot("bookmarks");
  await page.locator(".found").getByRole("button", { name: "See in the text" }).click();
  await until("the bookmarked passage", async () => (await focused()).id === asked);
  await key("b");
  await page.getByRole("button", { name: /^Bookmarks/ }).waitFor({ state: "detached" });

  // Earlier versions show what going back would change.
  await subject.getByRole("button", { name: "Earlier versions" }).click();
  await subject.locator(".versions del", { hasText: "More." }).first().waitFor();
  await shot("versions");
  await subject.locator(".versions").getByRole("button", { name: "Close" }).click();
  await until("the row to have the focus after the versions", async () => (await focused()).id === asked);

  // Marked words become a term, or open the one that already has them.
  const markWords = (from, to) => subject.locator(".source").evaluate((e, [from, to]) => window.getSelection().setBaseAndExtent(e.lastChild, from, e.lastChild, to), [from, to]);
  const at = (await subject.locator(".source").evaluate((e) => e.lastChild.data)).indexOf("静か");
  await markWords(at, at + 2);
  await key("g");
  await see("Add a term");
  if (await page.getByLabel(/^Original/).inputValue() !== "静か") throw new Error("the marked words were not filled in");
  await until("the translation to have the focus", async () => (await focused()).text === "Translation");
  await shot("new-term");
  await page.keyboard.type("quiet");
  await key("Enter");
  await see(/mentions? this term/);
  await press("Later");
  await page.locator(".drawer").waitFor({ state: "detached" });
  await until("the focus to return after adding a term", async () => (await focused()).id === asked);
  await markWords(at, at + 2);
  await key("g");
  await see("Edit term");
  if (await page.getByRole("textbox", { name: "Translation" }).inputValue() !== "quiet") throw new Error("the known term was not opened");
  await key("Escape");
  await until("the focus to return after closing a term", async () => (await focused()).id === asked);

  // Only the marked words are translated again, and only on request do they replace the old ones.
  const target = subject.locator(".target > p");
  await still();
  const older = await target.textContent();
  const word = older.split(" ")[1];
  await target.evaluate((e) => window.getSelection().setBaseAndExtent(e.firstChild, e.firstChild.data.indexOf(" ") + 1, e.firstChild, e.firstChild.data.indexOf(" ") + 3));
  await key("t");
  await subject.getByText(`Only “${word.replace(/\W+$/, "")}” will change.`).waitFor();
  await page.keyboard.type("Softer.");
  await until("the passage and the form to be in sight together", async () => {
    const [bars, text, form] = [await page.locator(".bars").boundingBox(), await target.boundingBox(), await subject.locator("form").boundingBox()];
    return text.y >= bars.y + bars.height && form.y + form.height <= 760;
  });
  await shot("redo-words");
  await key("Enter");
  await subject.getByText("New translation").waitFor();
  if ((await subject.locator(".redone ins").allTextContents()).join().trim() !== "anew") throw new Error("more than the marked words would change");
  if (await target.textContent() !== older) throw new Error("the text changed without being asked");
  await shot("redone-words");
  await until("the row to have the focus for the new text", async () => (await focused()).id === asked);
  await press("Use this text");
  await until("the new words", async () => await target.textContent() === older.replace(` ${word}`, ` anew ${word}`));
  await until("the focus to return after choosing", async () => (await focused()).id === asked);
  // Marked with the mouse across passages: each gets a new text of its own.
  await subject.evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  const [from, to] = [await target.boundingBox(), await page.locator(`#${asked} + .pair + .pair .target > p`).boundingBox()];
  await page.mouse.move(from.x + 40, from.y + 8);
  await page.mouse.down();
  await page.mouse.move(to.x + 60, to.y + 10, { steps: 8 });
  await page.mouse.up();
  await subject.getByRole("button", { name: "Translate again" }).click();
  await subject.getByText("The 3 marked passages will be translated again.").waitFor();
  await shot("redo-passages");
  await key("Enter");
  // The third one was translated again before, and the stand-in has only one text for it.
  await page.getByText("The model gave no other usable text.").waitFor();
  await page.locator(".redone").nth(1).waitFor();
  await shot("redone-passages");
  await subject.getByRole("button", { name: "Use all 2 new texts" }).click();
  await page.locator(".redone").first().waitFor({ state: "detached" });
  if (await page.locator(".target > p", { hasText: /^Revised\. / }).count() < 2) throw new Error("the new texts are not in use");
  // A new text that is not wanted leaves everything as it was.
  await subject.focus();
  const kept = await target.textContent();
  await target.evaluate((e) => window.getSelection().setBaseAndExtent(e.firstChild, 0, e.firstChild, 3));
  await key("t");
  await key("Enter");
  await subject.getByText("New translation").waitFor();
  await until("the row to have the focus for the new text", async () => (await focused()).id === asked);
  await press("Keep the old text");
  await subject.locator(".redone").waitFor({ state: "detached" });
  if (await target.textContent() !== kept) throw new Error("the unwanted text was used");
  await until("the focus to return after keeping the text", async () => (await focused()).id === asked);

  // Everything clean at once, the rest one problem after another.
  await approveClean();
  await more("Save as EPUB");
  await see("not ready");
  await shot("export-blocked");
  await key("Escape");
  const open = (k) => k.status !== "approved" && (k.openIssues > 0 || k.stale || k.status.startsWith("qa_"));
  for (let i = 0; i < 40 && (await parts()).some(open); i++) {
    const before = JSON.stringify(await parts());
    await press("Skip to the text");
    await key("n");
    await page.waitForTimeout(150);
    const row = page.locator(`#${(await focused()).id}`);
    if (await row.getByRole("button", { name: /Use this text|It is fine as it is/ }).count()) await press(/^(Use this text|It is fine as it is)$/);
    else await key("a");
    await until("the problem to be settled", async () => JSON.stringify(await parts()) !== before || i > 30);
  }
  if ((await parts()).some((k) => k.clean)) await approveClean();
  await shot("all-approved");
  const left = (await parts()).filter((k) => k.status !== "approved");
  if (left.length) throw new Error(`not approved: ${JSON.stringify(left)}`);
  await see("Every part is approved.");

  // The same button is at the end of a part, where reading it ends.
  const end = page.locator(".part-end").last();
  await end.getByRole("button", { name: "Take back approval" }).click();
  await see(/^\d+ of \d+ parts approved/);
  await shot("approve-at-the-end");
  await end.getByRole("button", { name: "Approve", exact: true }).click();
  await see("Every part is approved.");
  await more("Save as EPUB");
  await press("Save the book");
  await see("Saved to");
  const file = (await page.getByText("Saved to").innerText()).replace("Saved to ", "");
  if (readFileSync(file).subarray(0, 2).toString() !== "PK") throw new Error("not an EPUB");
  console.log("editor journey passed");
});
