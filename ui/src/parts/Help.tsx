import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { UpdateInfo, ViewMode } from "../bindings";
import { call } from "../ipc/client";
import { type Key, tr } from "../lib/i18n";
import { explain } from "../lib/state";
import { Drawer, Problem, useAction } from "./basics";
import { ShortcutList } from "./Shortcuts";
import { UpdateButton } from "./Update";

const ANSWERS: [Key, Key][] = [
  ["What does a translation cost?", "iveq is free. An online service charges you directly, and iveq shows an estimate before it starts. You can set a limit for each book. A model on this computer costs nothing."],
  ["Why did the translation stop?", "The bar above the text says why. Often iveq has a question about names, or it is two chapters ahead of you and goes on as you read. Everything finished so far is saved."],
  ["What can I do about a wrong passage?", "In the Reader, open the passage and choose “Something's off”. In the Editor you can correct the text yourself, ask the AI about it, or translate it again."],
  ["Where can I read the finished book?", "Here, or choose “Save as EPUB” and open the file in any e-reader or reading app."],
  ["Where are my books kept?", "On this computer only. While a book is translated, its text goes to the service you chose. With a model on this computer, nothing leaves it."],
  ["How do I move a book to another computer?", "Choose “Save a copy” in the Reader. On the other computer, open that file at the bottom of the shelf."],
];

export function Help({ view, close }: { view?: ViewMode; close: () => void }) {
  const about = useQuery({ queryKey: ["about"], queryFn: () => call("about", {}) });
  const [latest, setLatest] = useState<UpdateInfo | null | undefined>();
  const act = useAction();
  const check = () => act.run(async () => {
    setLatest(undefined);
    setLatest(await call("update_check", { asked: true }));
  });
  const link = (to: "source" | "report" | "latest_release", text: ReactNode) => <button className="link" onClick={() => void call("link_open", { link: to })}>{text}</button>;
  return (
    <Drawer wide title={tr("Help")} onClose={close}>
      <div className="answers">
        {ANSWERS.map(([q, a]) => <details key={q}><summary>{tr(q)}</summary><p>{tr(a)}</p></details>)}
        <details><summary>{tr("Which keys can I use?")}</summary>
          {view ? <ShortcutList view={view} /> : <><h3>{tr("Reader")}</h3><ShortcutList view="reader" /><h3>{tr("Editor")}</h3><ShortcutList view="editor" /></>}
        </details>
      </div>
      <Report />
      <section className="stack">
        <h3>{tr("About iveq")}</h3>
        {about.data && <p>{tr("Version {version}, {system}", { version: about.data.version, system: about.data.system })}</p>}
        {about.data?.system.startsWith("macOS") && <p className="note">{tr("The Mac version is experimental and much less tested than the ones for Windows and Linux. Please report what does not work.")}</p>}
        <p>{tr("iveq is free software under the MIT license. It is built with other open source software, listed with its source code.")} {link("source", tr("Source code and licenses"))}</p>
        <Problem>{act.error && tr("iveq could not look for a new version. Check your internet connection.")}</Problem>
        <div className="row"><button disabled={act.busy} onClick={() => void check()}>{act.busy ? tr("Checking…") : tr("Check for updates")}</button>
          {latest === null && <span className="good" role="status">{tr("This is the newest version.")}</span>}
          {latest && <span role="status">{tr("iveq {version} is available.", { version: latest.version })} {link("latest_release", latest.canInstall ? tr("What's new") : tr("See what's new and download"))}</span>}</div>
        {latest?.canInstall && <UpdateButton />}
      </section>
    </Drawer>
  );
}

function Report() {
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const log = useQuery({ queryKey: ["log"], enabled: open, staleTime: 0, gcTime: 0, queryFn: () => call("log_read", {}) });
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { if (box.current) box.current.scrollTop = box.current.scrollHeight; }, [log.data]);
  // Works without asking for the right to use the clipboard.
  const copy = () => { box.current!.select(); setCopied(document.execCommand("copy")); };
  return (
    <section className="stack">
      <h3>{tr("Report a problem")}</h3>
      <p>{tr("This opens a form on GitHub in your browser, with the version of iveq and your system filled in. iveq sends nothing by itself. The form needs a GitHub account, and everyone can read it.")}</p>
      <div className="row"><button onClick={() => void call("link_open", { link: "report" })}>{tr("Write a report")}</button>
        <button aria-expanded={open} onClick={() => { setOpen(!open); setCopied(false); }}>{open ? tr("Hide the error log") : tr("Show the error log")}</button></div>
      {open && <>
        <p className="hint">{tr("The log says what failed and when, without titles, text or keys. It stays on this computer unless you copy it into a report.")}</p>
        <Problem>{log.error && explain(log.error)}</Problem>
        {log.data === "" && <p>{tr("No errors so far.")}</p>}
        {log.data && <><textarea ref={box} className="log" readOnly rows={8} aria-label={tr("Error log")} lang="und" value={log.data} />
          <div className="row"><button onClick={copy}>{tr("Copy")}</button>{copied && <span className="good" role="status">{tr("It is copied.")}</span>}</div></>}
      </>}
    </section>
  );
}
