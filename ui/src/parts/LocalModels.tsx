import { useEffect, useRef, useState } from "react";
import type { LocalModel, LocalSetup, LocalState } from "../bindings";
import { call } from "../ipc/client";
import { client, explain, useLive, useLocal } from "../lib/state";
import { Problem, useAction } from "./basics";

const size = (gb: number) => (gb < 0.1 ? `${Math.max(1, Math.round(gb * 1000))} MB` : `${gb.toFixed(1)} GB`);
const busy = (s: LocalSetup | null) => !!s && !["ready", "stopped", "failed"].includes(s.step);

export function duration(hours: number): string {
  if (hours < 1) return "less than an hour";
  if (hours < 48) return `about ${Math.round(hours) === 1 ? "an hour" : `${Math.round(hours)} hours`}`;
  return `about ${Math.round(hours / 24)} days`;
}

export function LocalModels({ back }: { back: () => void }) {
  const q = useLocal();
  const check = useAction();
  if (q.error) return <Problem>{explain(q.error)}</Problem>;
  if (!q.data) return <p>Loading…</p>;
  const s = q.data;
  if (!s.supported) return <p className="note">iveq cannot run models on this kind of computer yet. Please choose an online service.</p>;
  if (!s.hardware) {
    const run = () => check.run(async () => client.setQueryData(["local"], await call("local_state", { check: true })));
    return (
      <section className="stack">
        <p>iveq can find out what this computer can run and suggest a model. For that it first downloads a small program, llama.cpp (about 30 MB).</p>
        <Problem>{check.error}</Problem>
        <button className="main" disabled={check.busy} onClick={() => void run()}>{check.busy ? "Checking…" : "Check this computer"}</button>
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
    if (confirm(`Delete ${m.name} from this computer? You can download it again later.`)) void act.run(async () => { await call("local_remove", { modelId: m.id }); await refresh(); });
  };
  const start = () => act.run(() => call("local_setup", { modelId: chosen!.id }));
  const result = s.setup && !working && s.setup.modelId === chosen?.id ? s.setup : null;
  const inUse = chosen?.id === s.active && result?.step !== "failed";
  const missing = chosen && !chosen.downloaded && chosen.sizeGb > h.freeDiskGb;

  return (
    <section ref={top} className="stack">
      <p>This computer has {h.gpu ? <><strong>{h.gpu}</strong>{h.gpuShared ? " (built-in graphics)" : ` with ${Math.round(h.gpuGb)} GB`}</> : "no graphics card iveq can use"} and {Math.round(h.memoryGb)} GB of memory.</p>
      {!s.recommended && <p className="note">This computer is probably too weak to translate a novel by itself. An online service will work much better.</p>}
      {s.recommended && (!h.gpu || h.gpuShared) && <p className="note">Without a separate graphics card, a novel takes many hours, and only small models fit. They make more mistakes than an online service, and iveq cannot catch all of them.</p>}
      <fieldset disabled={working}>
        <legend>Choose a model</legend>
        <div className="choices">
          {s.models.map((m) => (
            <div key={m.id} className="model">
              <label className="choice">
                <input type="radio" name="model" checked={chosen?.id === m.id} onChange={() => setPicked(m.id)} />
                <span>
                  <strong>{m.name}</strong>{m.id === s.recommended && <em className="tag">Recommended</em>}{m.id === s.active && <em className="tag">In use</em>}
                  <small>{m.about} {size(m.sizeGb)}{m.downloaded && !m.own && ", downloaded"}.{m.fits === false && <span className="note"> Probably too big for this computer.</span>}</small>
                </span>
              </label>
              {m.downloaded && !m.own && m.id !== s.active && <button type="button" className="quiet" aria-label={`Delete ${m.name}`} onClick={() => remove(m)}>Delete</button>}
            </div>
          ))}
        </div>
        <button type="button" className="link" onClick={() => void browse()}>Use a model file I already have (.gguf)</button>
      </fieldset>
      {working ? <Progress s={s.setup!} /> : <>
        <Problem>{act.error ?? (result?.error && explain(result.error))}</Problem>
        {missing && <p className="problem">You need {size(chosen.sizeGb)} of free disk space, but have {size(h.freeDiskGb)}.</p>}
        {inUse ? (
          <div className="stack">
            <p className="good" role="status">{chosen!.name} is ready.{result?.novelHours != null && ` A novel will take ${duration(result.novelHours)} on this computer.`}</p>
            {result?.novelHours != null && result.novelHours > 48 && <p className="hint">A smaller model is faster, and an online service faster still.</p>}
            <button type="button" className="main" onClick={back}>Continue</button>
          </div>
        ) : (
          <button type="button" className="main" disabled={!chosen || !!missing || act.busy || !!job} title={job ? "Pause the translation first" : undefined} onClick={() => void start()}>
            {!chosen ? "Choose a model" : chosen.downloaded ? "Use this model" : result?.step === "stopped" || result?.step === "failed" ? "Continue the download" : `Download ${size(chosen.sizeGb)} and use it`}
          </button>
        )}
      </>}
    </section>
  );
}

function Progress({ s }: { s: LocalSetup }) {
  const full = s.total > 0 && s.done >= s.total;
  const text = s.step === "starting" ? "Starting the model and trying a few sentences. This can take some minutes."
    : full ? "Checking the file…"
    : `Downloading, ${size(s.done / 1e9)} of ${size(s.total / 1e9)}`;
  return (
    <div className="stack">
      {s.step === "starting" || full ? <progress aria-label="Setting up" /> : <progress aria-label="Download" max={s.total} value={s.done} />}
      <p role="status">{text}</p>
      <div className="row"><button type="button" onClick={() => void call("local_cancel", {})}>Stop</button><span className="hint">You can leave this page. A stopped download continues where it left off.</span></div>
    </div>
  );
}
