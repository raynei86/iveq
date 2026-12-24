// Drives the real UI and the real app core in Chromium, from an empty shelf to an
// EPUB. Usage: node e2e/reader.mjs [SCREENSHOT_DIR]
import { copyFileSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950);
const { dir, page, shot, see, call, run } = await session({
  port: PORT, name: "novel.txt",
  content: [1, 2, 3, 4, 5, 6].map((c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 24 }, (_, p) =>
    `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n`).join("")).join(""),
});
writeFileSync(join(dir, "novel.gguf"), "GGUF stand-in");
const button = (name, exact = true) => page.getByRole("button", { name, exact });

await run(async () => {
  await page.goto(`http://127.0.0.1:${PORT}/`);
  await see("Read Japanese, Chinese and Korean novels in English");
  await shot("empty-shelf");

  // Import first, without an account.
  await button("Add a book").click();
  await see("Check the book");
  await page.getByLabel("Title").fill("Rain Gate");
  await shot("import");
  await button("Add to my books").click();
  await see("Translate this book");
  await shot("start-without-service");

  // A wrong key is explained, then the right one works.
  await button("Set up a service").click();
  await page.getByText("Another service").click();
  await page.getByLabel("Address").fill(`http://127.0.0.1:${PORT + 1}/v1`);
  await page.getByLabel("API key").fill("bad");
  await button("Save key").click();
  await see("password store is not available");
  await button("Save key").click();
  await button("Test and use this").click();
  await see("did not accept this API key");
  await shot("wrong-key");
  await page.getByLabel("API key").fill("good");
  await button("Save key").click();
  await button("Test and use this").click();
  await see("It works.");
  await shot("service-ready");

  // A key can be taken away again, but not by a slip.
  await button("Remove key").click();
  await button("Keep it").click();
  if (!(await call("provider_list"))[0].hasKey) throw new Error("the key is gone");
  await button("Remove key").click();
  await shot("remove-key");
  await page.locator(".note").getByRole("button", { name: "Remove key" }).click();
  await button("Remove key").waitFor({ state: "detached" });
  if ((await call("provider_list"))[0].hasKey) throw new Error("the key is still there");
  await page.getByLabel("API key").fill("good");
  await button("Save key").click();
  await button("Test and use this").click();
  await see("It works.");
  await button("Continue").click();

  await shot("start");
  await button("Start translating").click();
  await see("Translating the next chapters");
  await shot("translating");

  // Leaving and opening the book again really opens it.
  await page.getByRole("button", { name: /^Answer \d/ }).waitFor();
  await button("Your books").click();
  await page.locator(".book").click();

  await page.getByRole("button", { name: /^Answer \d/ }).click();
  await shot("questions");
  await button("He").first().click();
  await see("No open questions.");
  await button("Back to the book").click();
  await button("Continue").click();

  // Two chapters ahead, then more when the next one is opened.
  await see("The next chapters are ready.");
  await shot("ahead");
  const waiting = () => page.locator("nav li button.waiting").count();
  if (await waiting() !== 3) throw new Error(`${await waiting()} chapters are waiting instead of 3`);
  await page.locator("nav li button").nth(5).click();
  await button("Translate the 3 chapters up to here").waitFor();
  await shot("far-ahead");
  await page.locator("nav li button").nth(1).click();
  await page.locator("nav li button.ready").nth(3).waitFor();
  await see("The next chapters are ready.");
  if (await waiting() !== 2) throw new Error("it did not stop two chapters ahead");
  await button("Translate the whole book").click();
  await see("Finished.");
  await shot("finished");

  // A chapter, the original, and a remark.
  await page.locator("nav li button").nth(1).click();
  // One the critic has not already sent back, so the text is sure to change.
  const plain = page.locator(".passage.body").filter({ hasNotText: /Revised|Uncertain/ }).nth(2);
  const passage = page.locator(`#${await plain.getAttribute("id")}`);
  // Not innerText: that is empty until the browser has painted the passage.
  const before = await passage.locator("p").first().textContent();
  await passage.hover();
  await passage.getByRole("button", { name: "Original and corrections" }).click();
  await see("度目の雨やみ");
  await shot("original");
  await button("Something's off").click();
  await page.getByText("It sounds stiff").click();
  await shot("remark");
  await button("Translate it again").click();
  await see("has been translated again");
  if ((await passage.locator("p").first().textContent()) === before) throw new Error("the passage did not change");
  await shot("translated-again");
  await button("Go back to the old version").click();
  await passage.locator("aside").waitFor({ state: "detached" });
  const restored = await passage.locator("p").first().textContent();
  if (restored !== before) throw new Error(`the old version did not come back:\n${before}\n${restored}`);

  // Rename everywhere, with undo.
  await passage.hover();
  await passage.getByRole("button", { name: "Original and corrections" }).click();
  await button("Something's off").click();
  await page.getByText("A name is wrong").click();
  await button("Next").click();
  if (await page.getByText("Another name").count()) await page.getByText("Another name").click();
  await page.getByLabel("As it is written now").fill("rain");
  await page.getByLabel("It should be").fill("snow");
  await button("Find it in the book").click();
  await see(/Change “rain” to “snow” in \d+ passages/);
  await shot("rename");
  await button("Change all").click();
  await see("Changed “rain” to “snow”");
  await button("Undo").click();

  if (await button("Uncertain passages").count()) {
    await button("Uncertain passages").click();
    await page.locator(".card").first().waitFor();
    await shot("uncertain");
    await page.locator(".card").first().click();
    await page.locator(".passage.selected").waitFor();
  } else throw new Error("expected uncertain passages");

  await button("Save as EPUB").click();
  await see("The whole book is translated.");
  await shot("export");
  await page.locator("dialog button.main").click();
  await see("Saved to");
  const file = (await page.getByText("Saved to").innerText()).replace("Saved to ", "");
  if (readFileSync(file).subarray(0, 2).toString() !== "PK") throw new Error("not an EPUB");
  await button("Close").last().click();

  // Restarting the page loses nothing.
  await page.reload();
  await see("Your books");
  await page.locator(".book").getByText("Rain Gate").waitFor();
  await see("Finished");
  await shot("shelf");

  // A damaged book says so, and comes back from a saved copy.
  await page.locator(".book").click();
  const books = join(dir, "data", "books");
  const [book] = readdirSync(books).filter((f) => f.endsWith(".iveq"));
  await call("project_save_copy");
  copyFileSync(join(dir, "saved", "Rain Gate.iveq"), join(dir, "novel.iveq"));
  await button("Your books").click();
  await page.locator(".shelf").waitFor();
  await call("project_close");
  writeFileSync(join(books, book), "broken");
  await page.reload();
  await see("This book's file is damaged.");
  await shot("damaged");
  await button("Choose a saved copy").click();
  await see("Finished");
  // A model on this computer: recommended, stopped, continued, then an own file.
  await button("Translation service").click();
  await page.getByText("On this computer", { exact: true }).click();
  await shot("local-intro");
  await button("Check this computer").click();
  await see("NVIDIA GeForce RTX 3060");
  if (!(await page.getByRole("radio", { name: /Test Medium.*Recommended/ }).isChecked())) throw new Error("the recommended model is not selected");
  await shot("local-choose");
  await page.getByRole("button", { name: /^Download .* and use it/ }).click();
  await see("Downloading,");
  await shot("local-download");
  await button("Stop").click();
  await button("Continue the download").click();
  await see("Test Medium is ready.");
  await shot("local-ready");
  await button("Use a model file I already have (.gguf)").click();
  await page.getByRole("radio", { name: /novel/ }).waitFor();
  await button("Use this model").click();
  await see("novel is ready.");
  await shot("local-own");
  await button("Continue").click();
  await see("Your books");
  console.log("reader journey passed");
});
