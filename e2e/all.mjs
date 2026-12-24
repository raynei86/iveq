// Runs every journey, a few at a time, and shows the output of those that fail.
// Usage: node e2e/all.mjs [SCREENSHOT_DIR]. IVEQ_JOBS sets how many run at once.
import { spawn } from "node:child_process";
import { mkdirSync, readdirSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";

const folder = import.meta.dirname, shots = process.argv[2];
const helpers = ["all", "session", "png"];
// These take longest, so they start first.
const long = ["long", "interface", "two"];
const rest = readdirSync(folder).filter((f) => f.endsWith(".mjs")).map((f) => f.slice(0, -4)).filter((n) => !helpers.includes(n) && !long.includes(n));
const waiting = [...long, ...rest];
// Each is a browser, the app and a server. Too many at once make pages time out.
const jobs = Number(process.env.IVEQ_JOBS) || Math.max(1, Math.min(4, Math.floor(availableParallelism() / 2)));
const failed = [];

function journey(name) {
  const args = [join(folder, `${name}.mjs`)];
  if (shots) { const to = join(shots, name); mkdirSync(to, { recursive: true }); args.push(to); }
  const start = Date.now();
  return new Promise((done) => {
    const p = spawn(process.execPath, args);
    let out = "";
    for (const s of [p.stdout, p.stderr]) s.setEncoding("utf8").on("data", (d) => { out += d; });
    p.on("close", (code) => {
      const time = `${((Date.now() - start) / 1000).toFixed(0)} s`;
      if (code === 0) console.log(`ok   ${name} (${time})`);
      else { failed.push(name); console.log(`FAIL ${name} (${time})\n${out}`); }
      done();
    });
  });
}

const total = waiting.length;
await Promise.all(Array.from({ length: jobs }, async () => { while (waiting.length) await journey(waiting.shift()); }));
console.log(failed.length ? `${failed.length} of ${total} journeys failed: ${failed.join(", ")}` : `all ${total} journeys passed`);
process.exitCode = failed.length ? 1 : 0;
