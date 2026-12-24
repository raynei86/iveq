import { EditorView } from "@codemirror/view";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { tokenBadges } from "./editor/tokens";
import { call } from "./ipc/client";

/** Checks inside the real window what ordinary tests cannot. Runs only when the app
 *  is started with IVEQ_SELFTEST=1. */
export async function selfTest() {
  if (!isTauri() || !(await invoke<boolean>("selftest"))) return;
  const lines: string[] = [];
  let ok = true;
  const check = (name: string, good: boolean) => { ok &&= good; lines.push(`${good ? "ok  " : "FAIL"} ${name}`); };
  const refused = (name: string, args: Record<string, unknown> = {}) => invoke(name, args).then(() => false, () => true);

  check("commands reach the app", Array.isArray(await call("library_list", {})));
  const error = await call("project_open", { projectId: "none" }).catch((e: unknown) => e as { code?: string });
  check("errors keep their code", "code" in error && error.code === "not_found");
  let blocked = "";
  document.addEventListener("securitypolicyviolation", (e) => { blocked = e.effectiveDirective; });
  await fetch("https://example.com/").catch(() => undefined);
  await new Promise((r) => setTimeout(r, 100));
  check("the page cannot reach the internet", blocked === "connect-src");
  check("the page cannot open file dialogs itself", await refused("plugin:dialog|open", { options: {} }));
  check("the page cannot open links itself", await refused("plugin:opener|open_url", { url: "https://example.com" }));
  check("the page cannot send notifications itself", await refused("plugin:notification|notify", { options: { title: "x" } }));
  // Every system's window handles editable text in its own way.
  const box = document.body.appendChild(document.createElement("div"));
  const field = new EditorView({ parent: box, doc: "a[[TAG_01]]b[[/TAG_01]]", selection: { anchor: 1 }, extensions: tokenBadges() });
  field.focus();
  await new Promise((r) => setTimeout(r, 100));
  document.execCommand("insertText", false, "門x");
  await new Promise((r) => setTimeout(r, 100));
  check("typing beside a badge changes only the text", field.state.doc.toString() === "a門x[[TAG_01]]b[[/TAG_01]]");
  check("formatting shows as badges", box.querySelectorAll(".tok").length === 2);
  field.destroy();
  box.remove();
  await new Promise((r) => setTimeout(r, 300));
  check("the library is on screen", !!document.querySelector("h1"));
  await invoke("selftest_report", { report: lines.join("\n"), ok });
}
