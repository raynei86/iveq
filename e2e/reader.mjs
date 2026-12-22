// Drives the real UI and the real app core in Chromium, from an empty shelf to an
// EPUB. Usage: node e2e/reader.mjs [SCREENSHOT_DIR]
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";

const PORT = Number(process.env.IVEQ_PORT ?? 18950);
const dir = mkdtempSync(join(tmpdir(), "iveq-e2e-"));
const shots = process.argv[2];
if (shots) mkdirSync(shots, { recursive: true });
mkdirSync(join(dir, "saved"));
const novel = join(dir, "novel.txt");
writeFileSync(novel, [1, 2, 3, 4].map((c) => `第${c}章　雨の夜\n\n` + Array.from({ length: 24 }, (_, p) =>
  `　黒崎は${c}の門の下で${p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n`).join("")).join(""));

writeFileSync(join(dir, "novel.gguf"), "GGUF stand-in");

const bridge = spawn("target/debug/examples/dev-bridge", [PORT, join(dir, "data"), "target/ui-bridge", novel, join(dir, "saved"), 60].map(String), { stdio: ["ignore", "pipe", "inherit"] });
await new Promise((ok, no) => { bridge.stdout.on("data", (d) => String(d).includes("provider") && ok()); bridge.on("exit", no); });
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM ?? ["/usr/bin/chromium-browser", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync) });
const page = await browser.newPage({ viewport: { width: 1100, height: 760 } });
page.setDefaultTimeout(15000);
const problems = [];
page.on("pageerror", (e) => problems.push(String(e)));
page.on("console", (m) => { if (m.type() === "error" && !/status of 40[04]/.test(m.text())) problems.push(m.text()); });
let n = 0;
const shot = async (name) => { if (shots) await page.screenshot({ path: join(shots, `${String(++n).padStart(2, "0")}-${name}.png`) }); };
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const see = (text) => page.getByText(text).first().waitFor();

try {
  await page.goto(`http://127.0.0.1:${PORT}/`);
  await see("Read Japanese, Chinese and Korean novels in English");
  await shot("empty-shelf");

  // Import first, without an account.
  await button("Add a book").click();
  await see("Check the book");
  await page.getByLabel("Title").fill("Rain Gate");
  await shot("import");
  await button("Add to my books").click();
  await see("How should it read?");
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
  await button("Continue").click();

  await page.getByText("Light and casual").click();
  await shot("start");
  await button("Start translating").click();
  await see("% done");
  await shot("translating");

  await page.getByRole("button", { name: /^Answer \d/ }).click();
  await shot("questions");
  await button("He").first().click();
  await see("No open questions.");
  await button("Back to the book").click();
  await button("Continue").click();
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
  await page.getByText("Rain Gate").waitFor();
  await see("Finished");
  await shot("shelf");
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
  if (problems.length) throw new Error(`page errors:\n${problems.join("\n")}`);
  console.log("reader journey passed");
} catch (e) {
  await shot("failure");
  console.error(problems.join("\n"));
  throw e;
} finally {
  await browser.close();
  bridge.kill();
  rmSync(dir, { recursive: true, force: true });
}
