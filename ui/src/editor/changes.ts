export interface Change { text: string; kind: "same" | "added" | "gone" }

/** Formatting marks and words stay whole; scripts without spaces go by character. */
const UNITS = /\[\[\/?TAG_\d{2,}\/?\]\]|[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]|[\p{L}\p{N}\p{M}]+(?:['’][\p{L}]+)*|\s+|./gsu;
/** Beyond this, comparing takes noticeable time. */
const MOST = 4_000_000;

/** What turns one text into another, or `null` if they have too little in common
 *  for that to be easier to read than the new text by itself. */
export function changes(from: string, to: string): Change[] | null {
  const a: string[] = from.match(UNITS) ?? [], b: string[] = to.match(UNITS) ?? [];
  let start = 0, end = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  while (end < a.length - start && end < b.length - start && a.at(-1 - end) === b.at(-1 - end)) end++;
  const x = a.slice(start, a.length - end), y = b.slice(start, b.length - end);
  if (x.length * y.length > MOST) return null;
  // Longest common subsequence: `len` at (i, j) is for what follows both.
  const w = y.length + 1, len = new Uint16Array((x.length + 1) * w);
  for (let i = x.length - 1; i >= 0; i--) {
    for (let j = y.length - 1; j >= 0; j--) {
      len[i * w + j] = x[i] === y[j] ? len[(i + 1) * w + j + 1]! + 1 : Math.max(len[(i + 1) * w + j]!, len[i * w + j + 1]!);
    }
  }
  const out: Change[] = [];
  let gone = "", added = "";
  const flush = () => {
    if (gone) out.push({ text: gone, kind: "gone" });
    if (added) out.push({ text: added, kind: "added" });
    gone = added = "";
  };
  const same = (text: string) => {
    if (!text) return;
    flush();
    const last = out.at(-1);
    if (last?.kind === "same") last.text += text; else out.push({ text, kind: "same" });
  };
  same(a.slice(0, start).join(""));
  for (let i = 0, j = 0; i < x.length || j < y.length;) {
    if (i < x.length && j < y.length && x[i] === y[j]) {
      const changing = gone !== "" && added !== "";
      const next = x[i + 1] !== y[j + 1] && i + 1 < x.length && j + 1 < y.length;
      // A lone space between two changed words belongs to the change.
      if (changing && next && /^\s+$/.test(x[i]!)) { gone += x[i]; added += y[j]; } else same(x[i]!);
      i++; j++;
    } else if (j >= y.length || i < x.length && len[(i + 1) * w + j]! >= len[i * w + j + 1]!) gone += x[i++];
    else added += y[j++];
  }
  flush();
  same(b.slice(b.length - end).join(""));
  const kept = out.filter((c) => c.kind === "same").reduce((n, c) => n + c.text.trim().length, 0);
  return kept * 3 < Math.max(from.length, to.length) ? null : out;
}
