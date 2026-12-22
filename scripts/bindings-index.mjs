// Writes ui/src/bindings/index.ts, re-exporting every generated type.
import { readdirSync, writeFileSync } from "node:fs";
const dir = new URL("../ui/src/bindings/", import.meta.url);
const names = readdirSync(dir).filter((f) => f.endsWith(".ts") && f !== "index.ts").map((f) => f.slice(0, -3)).sort();
writeFileSync(new URL("index.ts", dir), names.map((n) => `export type * from "./${n}";\n`).join(""));
