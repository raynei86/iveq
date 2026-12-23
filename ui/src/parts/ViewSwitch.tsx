import { tr } from "../lib/i18n";
import type { ViewMode } from "../bindings";
import { call } from "../ipc/client";
import { client } from "../lib/state";
import { useAction } from "./basics";

/** Reader and Editor show the same book. A run in progress keeps its rules. */
export function ViewSwitch({ view }: { view: ViewMode }) {
  const act = useAction();
  const set = (v: ViewMode) => act.run(async () => { await call("view_set", { view: v }); await client.invalidateQueries({ queryKey: ["book"] }); });
  return (
    <div className="switch" role="group" aria-label={tr("View")}>
      {(["reader", "editor"] as const).map((v) => <button key={v} aria-pressed={view === v} disabled={act.busy} onClick={() => { if (v !== view) void set(v); }}>{v === "reader" ? tr("Reader") : tr("Editor")}</button>)}
    </div>
  );
}
