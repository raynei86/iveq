// Starts the real app core behind a local page, with a book file ready to open.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";

export async function session({ port, name, content, delay = 60, files = {}, env = {}, locale = "en-US" }) {
  const dir = mkdtempSync(join(tmpdir(), "iveq-e2e-"));
  const shots = process.argv[2];
  if (shots) mkdirSync(shots, { recursive: true });
  mkdirSync(join(dir, "saved"));
  const novel = join(dir, name);
  writeFileSync(novel, content);
  for (const [file, text] of Object.entries(files)) writeFileSync(join(dir, file), text);
  const bridge = spawn("target/debug/examples/dev-bridge", [port, join(dir, "data"), "target/ui-bridge", novel, join(dir, "saved"), delay].map(String), { env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "inherit"] });
  let printed = "";
  await new Promise((ok, no) => { bridge.stdout.on("data", (d) => { printed += d; if (printed.includes("provider")) ok(); }); bridge.on("exit", no); });
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM ?? ["/usr/bin/chromium-browser", "/usr/bin/google-chrome", "/usr/bin/chromium"].find(existsSync) });
  const page = await browser.newPage({ locale, viewport: { width: 1100, height: 760 } });
  page.setDefaultTimeout(8000);
  const problems = [];
  page.on("pageerror", (e) => problems.push(String(e)));
  page.on("console", (m) => { if (m.type() === "error" && !/status of 40[04]/.test(m.text())) problems.push(m.text()); });
  let n = 0;
  const shot = async (title) => { if (shots) await page.screenshot({ path: join(shots, `${String(++n).padStart(2, "0")}-${title}.png`) }); };
  const call = async (command, args = {}) => {
    const r = await fetch(`http://127.0.0.1:${port}/call`, { method: "POST", body: JSON.stringify({ name: command, args }) });
    const body = await r.json();
    if (!r.ok) throw new Error(`${command}: ${JSON.stringify(body)}`);
    return body;
  };
  return {
    dir, page, problems, shot, call, url: `http://127.0.0.1:${port}/`,
    /** What the app core has printed, such as what a stand-in updater did. */
    printed: () => printed,
    see: (text) => page.getByText(text).first().waitFor(),
    async run(journey) {
      try {
        await journey();
        if (problems.length) throw new Error(`page errors:\n${problems.join("\n")}`);
      } catch (e) {
        await shot("failure");
        console.error(problems.join("\n"));
        throw e;
      } finally {
        await browser.close();
        bridge.kill();
        rmSync(dir, { recursive: true, force: true });
      }
    },
  };
}
