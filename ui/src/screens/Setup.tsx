import { type Key, listed, tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { ModelInfo, ProviderConfig, ProviderKind } from "../bindings";
import { call } from "../ipc/client";
import { client, explain, useLive, useProviders, useStages } from "../lib/state";
import { Problem, useAction } from "../parts/basics";
import { LocalModels } from "../parts/LocalModels";

interface Service { kind: ProviderKind; name: Key; about: Key; note?: Key; url: string; link?: "opencode_keys" | "deepseek_keys" | "ollama_download"; linkText?: Key }
const SERVICES: Service[] = [
  { kind: "opencode", name: "OpenCode", about: "One account for many models. Pay only for what you use.", url: "https://opencode.ai/inference/openai/v1", link: "opencode_keys", linkText: "Get a key from OpenCode",
    note: "This uses the balance of your OpenCode account, so add some there first. It does not use a Go subscription." },
  { kind: "opencode_go", name: "OpenCode Go", about: "For people who already have this monthly subscription.", url: "https://opencode.ai/inference/go/openai/v1", link: "opencode_keys", linkText: "Get a key from OpenCode",
    note: "Translations use up the allowance of your plan. The prices iveq shows are estimates of that. You only pay extra if you let Go use your balance after its limit. OpenCode made Go for coding agents and watches for unusual use. If you are not sure that translating books is fine, ask OpenCode first." },
  { kind: "deepseek", name: "DeepSeek", about: "Low prices. Costs double during Chinese office hours.", url: "https://api.deepseek.com", link: "deepseek_keys", linkText: "Get a key from DeepSeek" },
  { kind: "local", name: "On this computer", about: "Free and private. Works best with a good graphics card.", url: "local" },
  { kind: "ollama", name: "Ollama", about: "For people who already use it.", url: "http://localhost:11434", link: "ollama_download", linkText: "Download Ollama" },
  { kind: "openai_compatible", name: "Another service", about: "Anything that works like the OpenAI API.", url: "" },
];

/** What a 225,000-character novel would cost, from the use measured in real runs. */
export function novelPrice(m: ModelInfo, careful: boolean): string {
  if (m.inputPrice === null || m.outputPrice === null) return tr("price unknown");
  const dollars = 0.225 * (6.4 * m.inputPrice + (careful ? 7 : 2) * m.outputPrice);
  if (dollars === 0) return tr("free");
  return tr("about ${n} a novel", { n: dollars < 1 ? dollars.toFixed(1) : String(Math.round(dollars)) });
}

export function Setup({ back }: { back: () => void }) {
  const providers = useProviders();
  const stages = useStages();
  if (!providers.data || !stages.data) return null;
  return <Form providers={providers.data} current={stages.data} back={back} />;
}

function Form({ providers, current, back }: { providers: ProviderConfig[]; current: { stage: string; providerId: string; model: string; thinking: boolean }[]; back: () => void }) {
  const used = current.find((s) => s.stage === "translator");
  const critic = current.find((s) => s.stage === "critic");
  const [kind, setKind] = useState<ProviderKind | null>(providers.find((p) => p.id === used?.providerId)?.kind ?? null);
  const service = SERVICES.find((s) => s.kind === kind);
  const saved = providers.find((p) => p.kind === kind);
  const [url, setUrl] = useState(saved?.baseUrl ?? "");
  const [key, setKey] = useState("");
  const [forget, setForget] = useState(false);
  const [model, setModel] = useState(used?.model ?? "");
  const [careful, setCareful] = useState(critic?.thinking ?? true);
  const [done, setDone] = useState(false);
  const [removing, setRemoving] = useState(false);
  const { job } = useLive();
  const connect = useAction();
  const finish = useAction(kind ?? undefined);
  const ollama = kind === "ollama";
  const ready = !!saved && kind !== "local" && (saved.hasKey || ollama || kind === "openai_compatible");
  const models = useQuery({
    queryKey: ["models", saved?.id, saved?.baseUrl, saved?.hasKey], enabled: ready,
    queryFn: () => call("provider_models", { id: saved!.id }),
  });

  const choose = (k: ProviderKind) => {
    setKind(k); setRemoving(false); setKey(""); setDone(false); setModel(""); connect.setError(null); finish.setError(null);
    setUrl(providers.find((p) => p.kind === k)?.baseUrl ?? "");
  };
  const save = () => connect.run(async () => {
    setDone(false);
    const config: ProviderConfig = {
      id: saved?.id ?? "", name: service!.name, kind: kind!, baseUrl: kind === "openai_compatible" ? url : service!.url,
      hasKey: false, maxConcurrency: 3,
    };
    const p = await call("provider_save", { config });
    try {
      if (key) await call("provider_set_key", { id: p.id, key, storage: forget ? "session" : "os_store" });
      setKey("");
    } catch (e) {
      if ((e as { code?: string }).code === "key_store_unavailable") setForget(true);
      throw e;
    } finally {
      await client.invalidateQueries({ queryKey: ["providers"] });
      // A new key can turn a refused model list into a working one.
      void client.invalidateQueries({ queryKey: ["models"] });
    }
  });
  const remove = () => connect.run(async () => {
    await call("provider_delete_key", { id: saved!.id });
    setRemoving(false); setDone(false);
    await client.invalidateQueries({ queryKey: ["providers"] });
    client.removeQueries({ queryKey: ["models"] });
  });
  const translating = !!job && current.some((s) => s.providerId === saved?.id);
  const list = models.data?.filter((m) => m.usable) ?? [];
  const picked = list.find((m) => m.id === model) ?? list.find((m) => m.recommended) ?? list[0];
  const test = () => finish.run(async () => {
    const r = await call("provider_test", { id: saved!.id, model: picked!.id });
    if (!r.ok) throw r.error;
    for (const stage of ["translator", "extractor", "critic"] as const) {
      await call("stage_settings_set", { settings: { stage, providerId: saved!.id, model: picked!.id, temperature: null, thinking: stage === "critic" && careful } });
    }
    await client.invalidateQueries({ queryKey: ["stages"] });
    await client.invalidateQueries({ queryKey: ["estimate"] });
    setDone(true);
  });

  return (
    <main className="page narrow">
      <header className="page-head"><h1>{tr("Translation service")}</h1><button onClick={back}>{tr("Back")}</button></header>
      <p>{tr("An AI model translates your book. Use an online service, which you pay directly, or run a free model on this computer.")}</p>
      <fieldset>
        <legend>{tr("Choose a service")}</legend>
        <div className="choices">
          {SERVICES.map((s) => (
            <label key={s.kind} className="choice">
              <input type="radio" name="service" checked={kind === s.kind} onChange={() => choose(s.kind)} />
              <span><strong>{tr(s.name)}</strong><small>{tr(s.about)}</small></span>
            </label>
          ))}
        </div>
      </fieldset>
      {kind === "local" && <LocalModels back={back} />}
      {service && kind !== "local" && (
        <form onSubmit={(e) => { e.preventDefault(); void save(); }}>
          {service.note && <p className="note">{tr(service.note)}</p>}
          {kind === "openai_compatible" && (
            <label>{tr("Address")}<input type="url" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://example.com/v1" required /></label>
          )}
          {!ollama && <>
            <label>{tr("API key")} <span className="hint">{tr("a password that lets iveq use your account")}</span>
              <input type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)}
                placeholder={saved?.hasKey ? tr("A key is saved. Enter a new one to replace it.") : ""} required={!saved?.hasKey && kind !== "openai_compatible"} /></label>
            <label className="tick"><input type="checkbox" checked={forget} onChange={(e) => setForget(e.target.checked)} />
              <span>{tr("Forget the key when I close iveq")}</span></label>
          </>}
          <Problem>{connect.error}</Problem>
          <div className="row">
            <button className={ready && !key ? "" : "main"} disabled={connect.busy}>{connect.busy ? tr("Saving…") : ollama ? tr("Connect") : tr("Save key")}</button>
            {service.link && <button type="button" className="link" onClick={() => void call("link_open", { link: service.link! })}>{tr(service.linkText!)}</button>}
            {saved?.hasKey && !removing && <button type="button" className="quiet" disabled={connect.busy || translating} title={translating ? tr("Pause the translation first") : undefined} onClick={() => setRemoving(true)}>{tr("Remove key")}</button>}
          </div>
          {saved?.hasKey && removing && <div className="note stack">
            <p>{tr("Remove the saved key from this computer? Books that use this service cannot be translated until you enter a key again.")}</p>
            <div className="row"><button type="button" autoFocus onClick={() => setRemoving(false)}>{tr("Keep it")}</button><button type="button" disabled={connect.busy || translating} onClick={() => void remove()}>{tr("Remove key")}</button></div>
          </div>}
        </form>
      )}
      {ready && (
        <form onSubmit={(e) => { e.preventDefault(); void test(); }}>
          {models.isLoading && <p>{tr("Loading models…")}</p>}
          <Problem>{models.error && explain(models.error)}</Problem>
          {models.isSuccess && list.length === 0 && <p className="note">{ollama ? tr("Ollama has no models yet. Download one in Ollama first.") : tr("This service offers no models iveq can use.")}</p>}
          {picked && <>
            <label>{tr("Model")}
              <select value={picked.id} onChange={(e) => { setModel(e.target.value); setDone(false); }}>
                {list.map((m) => <option key={m.id} value={m.id}>{listed([m.name + (m.recommended ? tr(" (recommended)") : ""), novelPrice(m, careful)])}</option>)}
              </select></label>
            <label className="tick"><input type="checkbox" checked={careful} onChange={(e) => { setCareful(e.target.checked); setDone(false); }} />
              <span>{tr("Check the translation carefully")} <small>{tr("Finds more mistakes, but makes up most of the cost.")}</small></span></label>
            <Problem>{finish.error}</Problem>
            {done ? (
              <div className="row"><p className="good" role="status">{tr("It works. You are ready to translate.")}</p><button type="button" className="main" onClick={back}>{tr("Continue")}</button></div>
            ) : (
              <button className="main" disabled={finish.busy || connect.busy || key !== ""}>{finish.busy ? tr("Testing…") : tr("Test and use this")}</button>
            )}
          </>}
        </form>
      )}
    </main>
  );
}
