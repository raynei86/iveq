import { afterEach, expect, test } from "vitest";
import { fromApp, joined, type Key, pickLang, setLang, tr } from "./i18n";
import { ZH } from "./zh";
import { ZH_APP } from "./zh-app";

afterEach(() => setLang("en"));
const UI = import.meta.glob<string>(["../**/*.{ts,tsx}", "!./zh.ts", "!./zh-app.ts", "!../**/*.test.ts"], { query: "?raw", import: "default", eager: true });
const RUST = import.meta.glob<string>(["../../../crates/{app,local,ingest,types,llm,store}/src/*.rs", "../../../crates/pipeline/src/{qa,book}.rs"], { query: "?raw", import: "default", eager: true });
const holes = (s: string) => [...new Set(s.match(/\{\w+\}/g))].sort();

test("the computer's language is used until someone chooses", () => {
  expect(pickLang(null, ["zh-CN", "en"])).toBe("zh-Hans");
  expect(pickLang(null, ["fr-FR", "zh-TW", "en"])).toBe("zh-Hans");
  expect(pickLang(null, ["en-GB", "zh-CN"])).toBe("en");
  expect(pickLang(null, ["ja"])).toBe("en");
  expect(pickLang("en", ["zh-CN"])).toBe("en");
  expect(pickLang("broken", ["zh-CN"])).toBe("zh-Hans");
});

test("numbers choose the English form, and Chinese has one", () => {
  const key = "{n} passage is still uncertain.|{n} passages are still uncertain.";
  expect(tr(key, { n: 1 })).toBe("1 passage is still uncertain.");
  expect(tr(key, { n: 1200 })).toBe("1,200 passages are still uncertain.");
  expect(joined([tr("Saved."), false, tr("Finished.")])).toBe("Saved. Finished.");
  setLang("zh-Hans");
  expect(tr(key, { n: 1 })).toBe("还有 1 个段落不确定。");
  expect(joined([tr("Saved."), false, tr("Finished.")])).toBe("已保存。已完成。");
  expect(document.documentElement.lang).toBe("zh-Hans");
});

test("texts from the app are recognised with their names and numbers", () => {
  expect(fromApp("Section 3")).toBe("Section 3");
  setLang("zh-Hans");
  expect(fromApp("Is “Section 3” how this name should be written?")).toBe("这个名字应该写作“Section 3”吗？");
  expect(fromApp("Should this be called “怪异” in Chinese?")).toContain("中文");
  expect(fromApp("This file looks Korean, but the book is Japanese. Is it the right one?")).toMatch(/韩文.*日文/);
  expect(fromApp("Formatting markers are wrong: marker 01 is missing; marker 02 appears more than once.")).toBe("格式标记有误：缺少标记 01；标记 02 重复出现。");
  expect(fromApp("\"第3卷\" is in Traditional Chinese. This book needs a volume in Simplified Chinese.")).toContain("“第3卷”是繁体");
  expect(fromApp("雨が降っていた。")).toBe("雨が降っていた。");
});

test("every Chinese text is used and keeps its blanks", () => {
  const source = Object.values(UI).join("\n");
  for (const [en, zh] of Object.entries(ZH)) {
    expect(source.includes(`"${en}"`), `unused: ${en}`).toBe(true);
    expect(holes(zh), en).toEqual(holes(en));
  }
  for (const [en, zh] of Object.entries(ZH_APP)) expect(holes(zh), en).toEqual(holes(en));
  expect(tr("Saved." satisfies Key)).toBe("Saved.");
});

/** Sentences in the Rust code that nobody reads in the window. */
const UNSEEN = [/^The reader (thinks|finds) /, /^A name is wrong here/];
test("every sentence the app core can show has a Chinese version", () => {
  setLang("zh-Hans");
  const missing: string[] = [];
  expect(Object.keys(RUST).length).toBeGreaterThan(30);
  for (const [f, rust] of Object.entries(RUST)) {
    const code = rust.split("#[cfg(test)]")[0]!.replace(/^\s*\/\/.*$/gm, "");
    for (const [, text] of code.matchAll(/"((?:[A-Z]|\{)[^"\n]* [^"\n]*[.?])"/g)) {
      const example = text!.replace(/\{[^}]*\}/g, "7");
      if (!UNSEEN.some((u) => u.test(text!)) && fromApp(example) === example) missing.push(`${f}: ${text}`);
    }
  }
  expect(missing).toEqual([]);
});
