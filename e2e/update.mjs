// A new version is installed with one button, on the shelf and in Help, and a failed
// download says so and can be tried again. Usage: node e2e/update.mjs [SCREENSHOT_DIR]
import { session } from "./session.mjs";

const PORT = Number(process.env.IVEQ_PORT ?? 18950) + 210;
const open = (port, install, locale = "en-US") =>
  session({ port, name: "novel.txt", content: "第1章\n\n　雨が降っていた。\n", locale, env: { IVEQ_UPDATE: "1", IVEQ_INSTALL: install } });
const button = (page, name) => page.getByRole("button", { name, exact: true });

const good = await open(PORT, "ok");
await good.run(async () => {
  const { page, see, shot, url, printed } = good;
  await page.goto(url);
  await see("iveq 99.0.1 is available.");
  await button(page, "What's new").waitFor();
  await button(page, "Skip this version").waitFor();
  await shot("offered");
  await button(page, "Update and restart").click();
  await see("Downloading… 50%");
  await shot("downloading");
  if (await button(page, "Update and restart").count()) throw new Error("the button can be pressed twice");
  // It stays in sight on other screens, and covers the window once it installs.
  await button(page, "Add a book").click();
  await see("Downloading… ");
  await shot("elsewhere");
  await page.getByRole("dialog", { name: "Installing…" }).waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("dialog", { name: "Installing…" }).waitFor();
  await shot("installing");
  for (let i = 0; !printed().includes("install\nrestart"); i++) {
    if (i > 50) throw new Error(`not restarted: ${printed()}`);
    await page.waitForTimeout(100);
  }
});

const bad = await open(PORT + 10, "fail");
await bad.run(async () => {
  const { page, see, shot, url } = bad;
  // The failed request is expected.
  await page.goto(url);
  await button(page, "Update and restart").click();
  await see("The new version could not be downloaded.");
  await button(page, "Download it yourself").waitFor();
  await shot("failed");
  await button(page, "Update and restart").click();
  await see("The new version could not be downloaded.");
  await button(page, "Help").click();
  await button(page, "Check for updates").click();
  await page.locator("dialog").getByRole("button", { name: "Update and restart", exact: true }).waitFor();
});

const broken = await open(PORT + 30, "broken");
await broken.run(async () => {
  const { page, see, shot, url } = broken;
  await page.goto(url);
  await button(page, "Update and restart").click();
  await button(page, "Add a book").click();
  // The person has left the shelf, and still hears of it.
  await see("The new version could not be installed.");
  await button(page, "Download it yourself").waitFor();
  await shot("failed-elsewhere");
  await page.goto(url);
  await button(page, "Update and restart").click();
  await see("The new version could not be installed.");
  await button(page, "Update and restart").click();
  // A new try starts from the beginning.
  await see("Downloading… 50%");
});

const chinese = await open(PORT + 20, "fail", "zh-CN");
await chinese.run(async () => {
  const { page, see, shot, url } = chinese;
  await page.goto(url);
  await see("iveq 有新版本：99.0.1。");
  await button(page, "更新内容").waitFor();
  await button(page, "更新并重启").click();
  await see("新版本下载失败。");
  await button(page, "自行下载").waitFor();
  await shot("chinese");
});
