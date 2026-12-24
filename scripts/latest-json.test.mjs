import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

const packages = {
  "windows-x86_64-nsis": "iveq_1.2.3_x64-setup.exe",
  "linux-x86_64-appimage": "iveq_1.2.3_amd64.AppImage",
  "linux-x86_64-deb": "iveq_1.2.3_amd64.deb",
  "linux-x86_64-rpm": "iveq-1.2.3-1.x86_64.rpm",
  "darwin-aarch64-app": "iveq_1.2.3_aarch64.app.tar.gz",
};

const made = [];
after(() => made.forEach((dir) => rmSync(dir, { recursive: true, force: true })));

function release(change = (f) => f) {
  const dir = mkdtempSync(join(tmpdir(), "iveq-release-"));
  made.push(dir);
  for (const name of Object.values(packages)) {
    writeFileSync(join(dir, name), "package");
    writeFileSync(join(dir, `${name}.sig`), `signature of ${name}\n`);
  }
  change(dir);
  return dir;
}
const says = (words) => (e) => e.stderr.toString().includes(words);
const run = (dir, version = "1.2.3") => execFileSync(process.execPath, [join(import.meta.dirname, "latest-json.mjs"), dir, version], { stdio: "pipe" });

test("writes an entry for every package", () => {
  const dir = release();
  run(dir);
  const { version, pub_date, platforms } = JSON.parse(readFileSync(join(dir, "latest.json"), "utf8"));
  assert.equal(version, "1.2.3");
  assert.ok(!Number.isNaN(Date.parse(pub_date)));
  assert.deepEqual(Object.keys(platforms).sort(), Object.keys(packages).sort());
  for (const [key, name] of Object.entries(packages)) {
    assert.deepEqual(platforms[key], { url: `https://github.com/raynei86/iveq/releases/download/v1.2.3/${name}`, signature: `signature of ${name}` });
  }
});

test("refuses when a signature is missing", () => {
  const dir = release((d) => writeFileSync(join(d, "iveq_1.2.3_amd64.deb.sig"), ""));
  assert.throws(() => run(dir), says("no signature in iveq_1.2.3_amd64.deb.sig"));
  assert.ok(!existsSync(join(dir, "latest.json")));
});

test("refuses a package of another version", () => {
  const dir = release();
  assert.throws(() => run(dir, "1.2.4"), says("no package of version 1.2.4"));
  assert.ok(!existsSync(join(dir, "latest.json")));
});
