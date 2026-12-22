import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { call } from "../ipc/client";
import { client, count, explain } from "../lib/state";
import { Drawer, Problem, useAction } from "./basics";

export function Export({ close }: { close: () => void }) {
  const check = useQuery({ queryKey: ["export"], queryFn: () => call("export_check", {}), staleTime: 0, gcTime: 0 });
  const [path, setPath] = useState<string | null>(null);
  const act = useAction();
  const save = (draft: boolean) => act.run(async () => {
    const p = await call("export_run", { options: { allowDraft: draft, acceptAsReader: !draft, layoutOverride: true } });
    if (p) { setPath(p); await client.invalidateQueries({ queryKey: ["book"] }); }
  });
  const c = check.data;
  return (
    <Drawer title="Save as EPUB" onClose={close}>
      <Problem>{check.error && explain(check.error)}</Problem>
      {path ? <>
        <p className="good" role="status">Saved to {path}</p>
        <div className="row"><button className="main" onClick={() => void call("export_reveal", {})}>Show in folder</button><button onClick={close}>Close</button></div>
      </> : c && (c.blockers.length > 0 ? <>
        <p>{count(c.blockers.length, "part")} of this book {c.blockers.length === 1 ? "is" : "are"} not translated yet. You can save an unfinished draft. Those parts stay in the original language.</p>
        <Problem>{act.error}</Problem>
        <button className="main" disabled={act.busy} onClick={() => void save(true)}>Save a draft</button>
      </> : <>
        <p>The whole book is translated. The file works in e-readers and reading apps.</p>
        {c.uncertain > 0 && <p className="note">{count(c.uncertain, "passage is", "passages are")} still uncertain. You can save anyway.</p>}
        <p className="hint">This is a machine translation, so some mistakes may have gone unnoticed.</p>
        <Problem>{act.error}</Problem>
        <button className="main" disabled={act.busy} onClick={() => void save(false)}>{act.busy ? "Saving…" : c.uncertain > 0 ? `Save with ${count(c.uncertain, "uncertain passage")}` : "Save the book"}</button>
      </>)}
    </Drawer>
  );
}
