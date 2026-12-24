// Puts the website together in target/site.
// Usage: node site/build.mjs [RELEASE_JSON], where RELEASE_JSON is the output of
// `gh release view --json assets`. Without it, the download links lead to the latest release.
import { copyFileSync, cpSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const out = join(root, "target/site");
rmSync(out, { recursive: true, force: true });
cpSync(join(root, "site"), out, { recursive: true, filter: (f) => !f.endsWith("build.mjs") });
cpSync(join(root, "docs/images"), join(out, "images"), { recursive: true });
copyFileSync(join(root, "src-tauri/icons/128x128@2x.png"), join(out, "icon.png"));

if (process.argv[2]) {
  const { assets } = JSON.parse(readFileSync(process.argv[2], "utf8"));
  const endings = { exe: "-setup.exe", rpm: ".rpm", deb: ".deb", appimage: ".AppImage", dmg: ".dmg" };
  for (const page of ["index.html", "zh/index.html"]) {
    let html = readFileSync(join(out, page), "utf8");
    for (const [kind, ending] of Object.entries(endings)) {
      const asset = assets.find((a) => a.name.endsWith(ending));
      // A release without one of the files is a mistake worth stopping for.
      if (!asset) throw new Error(`the release has no ${ending} file`);
      html = html.replace(new RegExp(`href="[^"]*" data-asset="${kind}"`), `href="${asset.url}" data-asset="${kind}"`);
    }
    writeFileSync(join(out, page), html);
  }
}
