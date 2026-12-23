import { fromApp, joined, rich, tr } from "../lib/i18n";
import { useEffect, useRef, useState } from "react";
import type { LocalModel, LocalSetup, LocalState } from "../bindings";
import { call } from "../ipc/client";
import { client, explain, useLive, useLocal } from "../lib/state";
import { Problem, useAction } from "./basics";

const size = (gb: number) => (gb < 0.1 ? `${Math.max(1, Math.round(gb * 1000))} MB` : `${gb.toFixed(1)} GB`);
const busy = (s: LocalSetup | null) => !!s && !["ready", "stopped", "failed"].includes(s.step);

export function duration(hours: number): string {
  if (hours < 1) return tr("less than an hour");
  if (hours < 48) return Math.round(hours) === 1 ? tr("about an hour") : tr("about {n} hours", { n: Math.round(hours) });
  return tr("about {n} days", { n: Math.round(hours / 24) });
}

export function LocalModels({ back }: { back: () => void }) {
  const q = useLocal();
  const check = useAction();
  if (q.error) return <Problem>{explain(q.error)}</Problem>;
  if (!q.data) return <p>{tr("Loading…")}</p>;
  const s = q.data;
  if (!s.supported) return <p className="note">{tr("iveq cannot run models on this kind of computer yet. Please choose an online service.")}</p>;
  if (!s.hardware) {
    const run = () => check.run(async () => client.setQueryData(["local"], await call("local_state", { check: true })));
    return (
      <section className="stack">
        <p>{tr("iveq can find out what this computer can run and suggest a model. For that it first downloads a small program, llama.cpp (about 30 MB).")}</p>
        <Problem>{check.error}</Problem>
        <button className="main" disabled={check.busy} onClick={() => void run()}>{check.busy ? tr("Checking…") : tr("Check this computer")}</button>
      </section>
    );
  }
  return <Choose s={s} back={back} />;
}

function Choose({ s, back }: { s: LocalState; back: () => void }) {
  const { job } = useLive();
  const act = useAction();
  const [picked, setPicked] = useState<string | null>(null);
  const h = s.hardware!;
  const top = useRef<HTMLElement>(null);
  useEffect(() => { top.current?.scrollIntoView({ block: "start" }); }, []);
  const working = busy(s.setup);
  const chosen = s.models.find((m) => m.id === (working ? s.setup!.modelId : (picked ?? s.active ?? s.recommended)));
  const refresh = () => client.invalidateQueries({ queryKey: ["local"] });
  const browse = () => act.run(async () => {
    const own = await call("local_pick_file", {});
    if (own) { await refresh(); setPicked(own.id); }
  });
  const remove = (m: LocalModel) => {
    if (confirm(tr("Delete {name} from this computer? You can download it again later.", { name: m.name }))) void act.run(async () => { await call("local_remove", { modelId: m.id }); await refresh(); });
  };
  const start = () => act.run(() => call("local_setup", { modelId: chosen!.id }));
  const result = s.setup && !working && s.setup.modelId === chosen?.id ? s.setup : null;
  const inUse = chosen?.id === s.active && result?.step !== "failed";
  const missing = chosen && !chosen.downloaded && chosen.sizeGb > h.freeDiskGb;

  return (
    <section ref={top} className="stack">
      <p>{h.gpu
        ? rich("This computer has {gpu} and {n} GB of memory.", { gpu: <><strong>{h.gpu}</strong>{h.gpuShared ? tr(" (built-in graphics)") : tr(" with {n} GB", { n: Math.round(h.gpuGb) })}</>, n: Math.round(h.memoryGb) })
        : tr("This computer has no graphics card iveq can use and {n} GB of memory.", { n: Math.round(h.memoryGb) })}</p>
      {!s.recommended && <p className="note">{tr("This computer is probably too weak to translate a novel by itself. An online service will work much better.")}</p>}
      {s.recommended && (!h.gpu || h.gpuShared) && <p className="note">{tr("Without a separate graphics card, a novel takes many hours, and only small models fit. They make more mistakes than an online service, and iveq cannot catch all of them.")}</p>}
      <fieldset disabled={working}>
        <legend>{tr("Choose a model")}</legend>
        <div className="choices">
          {s.models.map((m) => (
            <div key={m.id} className="model">
              <label className="choice">
                <input type="radio" name="model" checked={chosen?.id === m.id} onChange={() => setPicked(m.id)} />
                <span>
                  <strong>{m.name}</strong>{m.id === s.recommended && <em className="tag">{tr("Recommended")}</em>}{m.id === s.active && <em className="tag">{tr("In use")}</em>}
                  <small>{joined([fromApp(m.about), m.downloaded && !m.own ? tr("{size}, downloaded.", { size: size(m.sizeGb) }) : tr("{size}.", { size: size(m.sizeGb) })])}{m.fits === false && <span className="note"> {tr("Probably too big for this computer.")}</span>}</small>
                </span>
              </label>
              {m.downloaded && !m.own && m.id !== s.active && <button type="button" className="quiet" aria-label={tr("Delete {name}", { name: m.name })} onClick={() => remove(m)}>{tr("Delete")}</button>}
            </div>
          ))}
        </div>
        <button type="button" className="link" onClick={() => void browse()}>{tr("Use a model file I already have (.gguf)")}</button>
      </fieldset>
      {working ? <Progress s={s.setup!} /> : <>
        <Problem>{act.error ?? (result?.error && explain(result.error))}</Problem>
        {missing && <p className="problem">{tr("You need {need} of free disk space, but have {have}.", { need: size(chosen.sizeGb), have: size(h.freeDiskGb) })}</p>}
        {inUse ? (
          <div className="stack">
            <p className="good" role="status">{joined([tr("{name} is ready.", { name: chosen!.name }), result?.novelHours != null && tr("A novel will take {time} on this computer.", { time: duration(result.novelHours) })])}</p>
            {result?.novelHours != null && result.novelHours > 48 && <p className="hint">{tr("A smaller model is faster, and an online service faster still.")}</p>}
            <button type="button" className="main" onClick={back}>{tr("Continue")}</button>
          </div>
        ) : (
          <button type="button" className="main" disabled={!chosen || !!missing || act.busy || !!job} title={job ? tr("Pause the translation first") : undefined} onClick={() => void start()}>
            {!chosen ? tr("Choose a model") : chosen.downloaded ? tr("Use this model") : result?.step === "stopped" || result?.step === "failed" ? tr("Continue the download") : tr("Download {size} and use it", { size: size(chosen.sizeGb) })}
          </button>
        )}
      </>}
    </section>
  );
}

function Progress({ s }: { s: LocalSetup }) {
  const full = s.total > 0 && s.done >= s.total;
  const text = s.step === "starting" ? tr("Starting the model and trying a few sentences. This can take some minutes.")
    : full ? tr("Checking the file…")
    : tr("Downloading, {done} of {total}", { done: size(s.done / 1e9), total: size(s.total / 1e9) });
  return (
    <div className="stack">
      {s.step === "starting" || full ? <progress aria-label={tr("Setting up")} /> : <progress aria-label={tr("Download")} max={s.total} value={s.done} />}
      <p role="status">{text}</p>
      <div className="row"><button type="button" onClick={() => void call("local_cancel", {})}>{tr("Stop")}</button><span className="hint">{tr("You can leave this page. A stopped download continues where it left off.")}</span></div>
    </div>
  );
}
