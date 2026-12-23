import { fromApp, joined, tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { SeriesName, SeriesView, TargetLang } from "../bindings";
import { call } from "../ipc/client";
import { Note, Translated } from "./Note";
import { client, explain, useProviders, useStages } from "../lib/state";
import { useTarget } from "../lib/target";
import { Drawer, Problem, useAction } from "./basics";

const useSeries = (book: string) => useQuery({ queryKey: ["series", book], queryFn: () => call("series_get", {}) });

/** Before the first run: which volumes came before this one. */
export function EarlierVolumes({ book, target }: { book: string; target: TargetLang }) {
  const q = useSeries(book);
  const act = useAction();
  const stages = useStages(), providers = useProviders();
  const service = providers.data?.find((p) => p.id === stages.data?.find((s) => s.stage === "extractor")?.providerId);
  const here = service?.kind === "local" || service?.kind === "ollama";
  const use = (v: SeriesView | null) => {
    if (!v) return;
    drafts.delete(book);
    client.setQueryData(["series", book], v);
    void client.invalidateQueries({ queryKey: ["estimate"] });
  };
  const volumes = q.data?.volumes ?? [];
  const add = () => act.run(async () => use(await call("series_add", {})));
  const arrange = (keep: number[]) => act.run(async () => use(await call("series_arrange", { keep })));
  const order = volumes.map((_, i) => i + 1);
  const up = (i: number) => { const o = [...order]; [o[i - 1], o[i]] = [o[i]!, o[i - 1]!]; return o; };
  return (
    <fieldset className="series">
      <legend>{tr("Does this continue a series?")}</legend>
      <p className="hint">{target === "zh-Hans"
        ? tr("Add the earlier volumes in Simplified Chinese, official or fan-made. iveq then uses the same names and a similar voice, and knows the story so far. You don't need the originals.")
        : tr("Add the earlier volumes in English, official or fan-made. iveq then uses the same names and a similar voice, and knows the story so far. You don't need the originals.")}</p>
      {volumes.length > 0 && (
        <ol className="volumes">
          {volumes.map((v, i) => (
            <li key={`${i} ${v.title}`}>
              <span>{v.title} <small>{target === "zh-Hans" ? tr("{n} character|{n} characters", { n: v.length }) : tr("{n} word|{n} words", { n: v.length })}</small></span>
              {i > 0 && <button type="button" className="quiet" disabled={act.busy} aria-label={tr("Move {title} up", { title: v.title })} onClick={() => void arrange(up(i))}>{tr("Move up")}</button>}
              <button type="button" className="quiet" disabled={act.busy} aria-label={tr("Remove {title}", { title: v.title })} onClick={() => void arrange(order.filter((n) => n !== i + 1))}>{tr("Remove")}</button>
            </li>
          ))}
        </ol>
      )}
      {volumes.length > 1 && <p className="hint">{tr("Put them in reading order. If a name changed, the latest volume counts.")}</p>}
      <Problem>{act.error ?? (q.error && explain(q.error))}</Problem>
      <button type="button" disabled={act.busy} onClick={() => void add()}>{act.busy ? tr("Reading…") : volumes.length > 0 ? tr("Add more volumes") : tr("Add earlier volumes")}</button>
      {volumes.length > 0 && (here
        ? <p className="note">{tr("A model on this computer may need hours to read these, and it matches names less well.")}</p>
        : <p className="hint">{tr("The text of these volumes is sent to {service}, like the book itself.", { service: service ? fromApp(service.name) : tr("the AI service you choose") })}</p>)}
    </fieldset>
  );
}

/** Only what was changed. A name set to `null` is not the same name. */
interface Draft { names: Record<string, string | null>; recap: string | null }
/** Kept when the panel closes, so nobody has to type corrections twice. */
const drafts = new Map<string, Draft>();

/** After the earlier volumes have been read: names to confirm, and the recap. */
export function SeriesNames({ book, close }: { book: string; close: () => void }) {
  const q = useSeries(book);
  return (
    <Drawer wide title={tr("Names from the earlier volumes")} onClose={close}>
      <Problem>{q.error && explain(q.error)}</Problem>
      {q.data && <Check book={book} v={q.data} close={close} />}
    </Drawer>
  );
}

function Check({ book, v, close }: { book: string; v: SeriesView; close: () => void }) {
  const [draft, setDraft] = useState<Draft>(() => drafts.get(book) ?? { names: {}, recap: null });
  const change = (d: Draft) => { drafts.set(book, d); setDraft(d); };
  const written = (n: SeriesName) => { const x = draft.names[n.entryId]; return x === undefined ? n.name : x; };
  const recap = draft.recap ?? v.recap ?? "";
  const act = useAction();
  const kept = v.names.filter((n) => written(n) !== null).length;
  const save = () => act.run(async () => {
    if (recap.trim() && recap !== v.recap) await call("summary_set", { chapterId: "ch00", kind: "story_so_far", body: recap });
    await call("series_decide", { decisions: v.names.map((n) => ({ entryId: n.entryId, name: written(n) })) });
    drafts.delete(book);
    await call("job_resume", {});
    for (const k of ["series", "book", "terms"]) void client.invalidateQueries({ queryKey: [k] });
    close();
  });
  const doubtful = v.names.filter((n) => !n.sure), sure = v.names.filter((n) => n.sure);
  const rows = (names: SeriesName[]) => (
    <ul className="terms names">
      {names.map((n) => <Name key={n.entryId} n={n} value={written(n)} set={(x) => change({ ...draft, names: { ...draft.names, [n.entryId]: x } })} />)}
    </ul>
  );
  return (
    // Enter in one name must not approve the whole list; that takes the button.
    <form onKeyDown={(e) => { if (e.key === "Enter" && e.target instanceof HTMLInputElement) e.preventDefault(); }}
      onSubmit={(e) => { e.preventDefault(); void save(); }}>
      {v.names.length === 0 ? <p>{tr("No names are waiting for you.")}</p>
        : <p>{joined([
          tr("iveq found {n} name from the earlier volumes in this book.|iveq found {n} names from the earlier volumes in this book.", { n: v.names.length }),
          tr("Correct any that are wrong. Nothing is final until you use them."),
          v.recap !== null && tr("Below the names is the story so far, which you can correct too."),
        ])}</p>}
      {doubtful.length > 0 && <><h3>{tr("Please check")}</h3><p className="hint">{tr("iveq is not sure about these.")}</p>{rows(doubtful)}</>}
      {sure.length > 0 && <><h3>{tr("Probably right")}</h3>{doubtful.length > 0 && <p className="hint">{tr("A quick look is still worth it.")}</p>}{rows(sure)}</>}
      {v.recap !== null && <Translated text={v.recap} />}
      {v.recap !== null && <label>{tr("The story so far")} <span className="hint">{tr("The model reads this before chapter 1. Correct anything that is wrong.")}</span>
        <textarea rows={8} maxLength={20000} value={recap} onChange={(e) => change({ ...draft, recap: e.target.value })} /></label>}
      <Problem>{act.error}</Problem>
      <div className="row bottom">
        <button className="main" disabled={act.busy}>{kept > 0 ? tr("Use {n} name and continue|Use {n} names and continue", { n: kept }) : tr("Continue")}</button>
        <button type="button" onClick={close}>{tr("Decide later")}</button>
      </div>
    </form>
  );
}

function Name({ n, value, set }: { n: SeriesName; value: string | null; set: (x: string | null) => void }) {
  const lang = useTarget();
  const last = Math.max(...n.options.map((o) => o.volume));
  return (
    <li>
      <div>
        <strong lang="und">{n.sourceTerm}</strong>
        {n.about && <small><Note text={n.about} /></small>}
        {n.example && <small lang="und">{n.example}</small>}
      </div>
      <div>
        {value === null ? <p className="row">{tr("Treated as a new name.")} <button type="button" className="quiet" onClick={() => set(n.name)}>{tr("Undo")}</button></p> : <>
          <div className="row">
            <input lang={lang} aria-label={lang === "zh-Hans" ? tr("Chinese for {term}", { term: n.sourceTerm }) : tr("English for {term}", { term: n.sourceTerm })} required maxLength={500} value={value} onChange={(e) => set(e.target.value)} />
            <button type="button" className="quiet" aria-label={tr("{term} is not the same name", { term: n.sourceTerm })} onClick={() => set(null)}>{tr("Not the same")}</button>
          </div>
          {n.options.length > 1 && (
            <div className="row small" role="group" aria-label={tr("Earlier translations of {term}", { term: n.sourceTerm })}>
              {n.options.map((o) => (
                <button type="button" key={o.name} lang={lang} aria-pressed={value === o.name} onClick={() => set(o.name)}>
                  {o.name} <small>{last > 1 ? tr("{n} time in volume {volume}|{n} times in volume {volume}", { n: o.uses, volume: o.volume }) : tr("{n} time|{n} times", { n: o.uses })}</small>
                </button>
              ))}
            </div>
          )}
        </>}
      </div>
    </li>
  );
}
