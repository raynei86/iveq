// What makes long runs easier: waiting for cheaper hours, notifications
// and a question before closing. Also the notice about updates.
// Usage: node e2e/long.mjs [SCREENSHOT_DIR]
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 90;
const chapter = (c) => `<h1>第${c}章</h1>` + Array.from({ length: 8 }, (_, p) => `<p>黒崎は第${c}の門の下で${p}度目の雨やみを待っていた。</p>`).join("");
// It is a busy hour for the app all along.
const { page, problems, shot, see, run, call, url } = await session({ port: PORT, name: "novel.html", delay: 150, env: { IVEQ_BUSY: "1", IVEQ_UPDATE: "1" }, content: `<html><body>${[1, 2, 3].map(chapter).join("")}</body></html>` });
const button = (name, exact = true) => page.getByRole("button", { name, exact });
const jobs = () => call("job_list");
const done = async () => (await call("chapter_tree")).flatMap((c) => c.chunks).filter((k) => !["pending", "translating"].includes(k.status)).length;

await run(async () => {
  // The page has its own clock, for the button during a run.
  await page.clock.setFixedTime(new Date("2026-12-22T02:00:00Z"));
  const p = await call("provider_save", { config: { id: "", name: "Test", kind: "deepseek", baseUrl: `http://127.0.0.1:${PORT + 1}/v1`, hasKey: false, maxConcurrency: 2 } });
  await call("provider_set_key", { id: p.id, key: "good", storage: "session" });
  await call("provider_models", { id: p.id });
  for (const stage of ["translator", "extractor", "critic"]) await call("stage_settings_set", { settings: { stage, providerId: p.id, model: "deepseek-flash", temperature: null, thinking: false } });
  await page.goto(url);
  // A newer version is offered until it is skipped, also after a restart.
  await see("iveq 99.0.1 is available.");
  await shot("update");
  await button("Skip this version").click();
  await page.reload();
  await button("Add a book").waitFor();
  await page.waitForTimeout(500);
  if (await page.getByText("99.0.1").count()) throw new Error("the skipped version is offered again");

  // Someone who asks is told all the same. The log holds an error of the page, without its words.
  await page.evaluate(() => { addEventListener("fault", () => { throw new TypeError("private words"); }); dispatchEvent(new Event("fault")); });
  await page.waitForTimeout(300);
  problems.length = 0;
  await button("Help").click();
  await see("Version ");
  await button("Check for updates").click();
  await see("iveq 99.0.1 is available.");
  await page.getByText("What does a translation cost?").click();
  await see("iveq is free.");
  await button("Show the error log").click();
  const log = page.getByLabel("Error log");
  await log.waitFor();
  if (!/page TypeError/.test(await log.inputValue()) || /private/.test(await log.inputValue())) throw new Error(await log.inputValue());
  await button("Copy").click();
  await see("It is copied.");
  await shot("help");
  await page.keyboard.press("Escape");
  await button("Add a book").click();
  await button("Add to my books").click();

  // Waiting leaves the busy hours out of the price.
  await see("busy hours");
  await page.getByLabel("Wait for cheaper hours").check();
  await page.getByText("busy hours").waitFor({ state: "detached" });
  await shot("choice");
  await button("Start translating").click();
  await see(/^Waiting until /);
  await page.waitForTimeout(400);
  await shot("waiting");
  if (await done() !== 0) throw new Error("something was translated in busy hours");
  // The window can be loaded again meanwhile.
  await page.reload();
  await button(/^novel/, false).click();
  await see(/^Waiting until /);

  // Going on at once, then deciding to wait after all.
  await button("Don't wait").click();
  await see(/^Translating/);
  await button("Wait for cheaper hours").click();
  await see(/^Waiting until /);
  if ((await jobs())[0]?.waitingUntil !== "2026-12-22T04:00:00Z") throw new Error(JSON.stringify(await jobs()));
  await button("Pause").click();
  await see(/^Paused\./);
  await button("Continue").click();
  await see(/^Waiting until /);

  // Closing the window in the middle of a run asks first, and Escape goes on.
  const desktop = () => page.evaluate(() => window.desktopCalls ?? []);
  const close = async () => { if (await (await fetch(`${url}close`)).text() !== "true") throw new Error("closing did not ask"); await see("iveq is still translating"); };
  await close();
  await shot("closing");
  await page.keyboard.press("Escape");
  await page.getByText("iveq is still translating").waitFor({ state: "detached" });
  await close();
  await button("Close iveq").click();
  if (JSON.stringify((await desktop()).map((d) => d.close)) !== "[false,true]") throw new Error(JSON.stringify(await desktop()));

  // Someone in another window hears that iveq needs an answer.
  await page.evaluate(() => { document.hasFocus = () => false; });
  await button("Don't wait").click();
  await button(/^Continue without/).click({ timeout: 20000 });
  await see("The next chapters are ready.").catch(() => see("Finished."));
  const told = (await desktop()).filter((d) => d.name === "notify");
  if (told[0]?.title !== "novel" || !told[0].body.startsWith("The first chapter is ready to read.") || told.length !== 2) throw new Error(JSON.stringify(told));
  if (await (await fetch(`${url}close`)).text() !== "false") throw new Error("closing asks without a run");
  console.log("long journey passed");
});
