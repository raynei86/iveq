import { cursorCharRight, defaultKeymap, deleteCharBackward, history, historyKeymap, undo } from "@codemirror/commands";
import { EditorView, keymap } from "@codemirror/view";
import { Channel, invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import type { TokenIssue } from "../bindings/TokenIssue";
import { tokenBadges } from "../editor/tokens";
import "./spike.css";

const SOURCE = "「[[TAG_01]]待て[[/TAG_01]]」と彼は言った。[[TAG_02/]]";
const START = "“[[TAG_01]]Wait[[/TAG_01]],” he said.[[TAG_02/]]";
const LABELS = { "01": "italic", "02": "note" };

function makeEditor(parent: HTMLElement, onChange: (text: string) => void) {
  return new EditorView({
    doc: START,
    parent,
    extensions: [tokenBadges(LABELS), history(), keymap.of([...defaultKeymap, ...historyKeymap]), EditorView.lineWrapping,
      EditorView.updateListener.of((u) => { if (u.docChanged) onChange(u.state.doc.toString()); })],
  });
}

export function Spike() {
  const host = useRef<HTMLDivElement>(null);
  const [text, setText] = useState(START);
  const [issues, setIssues] = useState<TokenIssue[]>([]);
  const [log, setLog] = useState<string[]>([]);
  const [report, setReport] = useState("");

  useEffect(() => {
    const view = makeEditor(host.current!, setText);
    const note = (e: Event) => setLog((l) => [`${e.type}: ${(e as CompositionEvent).data ?? ""}`, ...l].slice(0, 12));
    const kinds = ["compositionstart", "compositionupdate", "compositionend"];
    kinds.forEach((k) => view.contentDOM.addEventListener(k, note));
    invoke<boolean>("spike_selftest").then((auto) => { if (auto) void selfTest().then(setReport); });
    return () => view.destroy();
  }, []);
  useEffect(() => { void invoke<TokenIssue[]>("spike_validate", { source: SOURCE, text }).then(setIssues); }, [text]);

  return (
    <main>
      <h1>Token editor check</h1>
      <p>Original: 「<i>待て</i>」と彼は言った。</p>
      <div ref={host} className="editor" />
      <p role="status" className={issues.length ? "bad" : "good"}>
        {issues.length ? `Formatting problem: ${issues.map((i) => `${i.problem} ${i.token}`).join(", ")}` : "Formatting is intact"}
      </p>
      <h2>Please try with your Japanese, Chinese or Korean keyboard</h2>
      <ol>
        <li>Type a word before, inside and right after each badge.</li>
        <li>Cancel a half-typed word with Escape.</li>
        <li>Delete a badge, then undo with Ctrl+Z.</li>
      </ol>
      <p>Text as stored: <code>{text}</code></p>
      <button onClick={() => void selfTest().then(setReport)}>Run automatic checks</button>
      <pre>{report}</pre>
      <pre aria-label="Keyboard events">{log.join("\n")}</pre>
    </main>
  );
}

async function selfTest(): Promise<string> {
  const lines: string[] = [navigator.userAgent];
  let ok = true;
  const check = (name: string, pass: boolean, extra = "") => { ok &&= pass; lines.push(`${pass ? "PASS" : "FAIL"}  ${name} ${extra}`); };
  try {
    const box = document.body.appendChild(document.createElement("div"));
    const v = makeEditor(box, () => {});
    const doc = () => v.state.doc.toString();
    const settle = () => new Promise((r) => setTimeout(r, 60));
    check("badges are drawn", box.querySelectorAll(".tok").length === 3);
    check("raw tokens are hidden", !box.textContent!.includes("TAG_"));
    v.focus();
    v.dispatch({ selection: { anchor: 1 } });
    cursorCharRight(v);
    check("cursor steps over a badge", v.state.selection.main.head === 11);
    // These go through the browser's own editing, as real typing does.
    document.execCommand("insertText", false, "待");
    await settle();
    check("native text input next to a badge", doc().includes("[[TAG_01]]待Wait"), doc());
    document.execCommand("delete");
    await settle();
    check("native delete keeps the badge", doc() === START, doc());
    deleteCharBackward(v);
    check("deleting a badge removes the whole token", !doc().includes("[[TAG_01]]"));
    const found = await invoke<TokenIssue[]>("spike_validate", { source: SOURCE, text: doc() });
    check("backend reports the damage", found.length > 0, JSON.stringify(found));
    undo(v);
    check("undo restores it", doc() === START);
    const n = 20000, got: number[] = [], t = performance.now();
    await new Promise<void>((done, fail) => {
      const ch = new Channel<number>();
      ch.onmessage = (i) => { got.push(i); if (got.length === n) done(); };
      setTimeout(() => fail(new Error(`only ${got.length} of ${n} messages`)), 20000);
      void invoke("spike_stream", { count: n, channel: ch });
    });
    check(`${n} channel messages arrive in order`, got.every((x, i) => x === i), `${Math.round(performance.now() - t)} ms`);
    const violations: string[] = [];
    document.addEventListener("securitypolicyviolation", (e) => violations.push(e.violatedDirective));
    await fetch("https://example.com/", { mode: "no-cors" }).catch(() => {});
    const img = new Image();
    img.src = "https://example.com/x.png";
    await settle();
    check("security policy blocks remote requests", violations.some((d) => d.startsWith("connect")) && violations.some((d) => d.startsWith("img")), violations.join(", "));
    let denied = false;
    try { await invoke("plugin:window|set_title", { label: "main", value: "x" }); } catch { denied = true; }
    check("ungranted window command is denied", denied);
    v.destroy();
    box.remove();
  } catch (e) { check("no exceptions", false, String(e)); }
  const report = lines.join("\n");
  await invoke("spike_report", { report, ok });
  return report;
}
