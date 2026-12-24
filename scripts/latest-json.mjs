// Writes latest.json, which tells installed copies where the new version is.
// Usage: node scripts/latest-json.mjs FOLDER VERSION, with the release's packages and
// their signatures in FOLDER.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Every key names the kind of package, so no copy is ever offered another kind.
const endings = {
  "windows-x86_64-nsis": "_x64-setup.exe",
  "linux-x86_64-appimage": "_amd64.AppImage",
  "linux-x86_64-deb": "_amd64.deb",
  "linux-x86_64-rpm": ".x86_64.rpm",
  "darwin-aarch64-app": "_aarch64.app.tar.gz",
};

const [folder, version] = process.argv.slice(2);
const stop = (why) => {
  console.error(why);
  process.exit(1);
};
if (!folder || !version) stop("Usage: node scripts/latest-json.mjs FOLDER VERSION");

const files = readdirSync(folder);
const platforms = {};
for (const [key, ending] of Object.entries(endings)) {
  const file = files.find((f) => f.endsWith(ending) && (f.includes(`_${version}_`) || f.includes(`-${version}-`)));
  if (!file) stop(`no package of version ${version} ending in ${ending}`);
  const signature = files.includes(`${file}.sig`) ? readFileSync(join(folder, `${file}.sig`), "utf8").trim() : "";
  if (!signature) stop(`no signature in ${file}.sig`);
  platforms[key] = { url: `https://github.com/raynei86/iveq/releases/download/v${version}/${file}`, signature };
}
writeFileSync(join(folder, "latest.json"), `${JSON.stringify({ version, pub_date: new Date().toISOString(), platforms }, null, 2)}\n`);
