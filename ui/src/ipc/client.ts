import { Channel, invoke } from "@tauri-apps/api/core";
import type { AppError, EventEnvelope, Snapshot } from "../bindings";
import type { Commands, Invoke } from "./commands";

/** `pnpm build:bridge` makes a page that talks to the developer bridge instead of
 *  the desktop window. That branch is removed from normal builds. */
const BRIDGE = import.meta.env.MODE === "bridge";

export const call: Invoke = async (name, args) => {
  if (BRIDGE) {
    const r = await fetch("/call", { method: "POST", body: JSON.stringify({ name, args }) });
    const body = await r.json();
    if (!r.ok) throw body as AppError;
    return body as Commands[typeof name]["result"];
  }
  return invoke("call", { name, args });
};

/** Things only the desktop window can do. The bridge build lists them for tests. */
interface Desktop { notify: { title: string; body: string }; close_answer: { close: boolean }; fullscreen: { on: boolean } }
export function desktop<N extends keyof Desktop>(name: N, args: Desktop[N]) {
  if (BRIDGE) ((window as { desktopCalls?: unknown[] }).desktopCalls ??= []).push({ name, ...args });
  else void invoke(name, { ...args }).catch(() => undefined);
}

export function connect(onEvent: (e: EventEnvelope) => void, onSnapshot: (s: Snapshot) => void) {
  if (BRIDGE) {
    const source = new EventSource("/events");
    source.addEventListener("snapshot", (e) => onSnapshot(JSON.parse((e as MessageEvent<string>).data)));
    source.onmessage = (e) => onEvent(JSON.parse(e.data));
    return;
  }
  const channel = new Channel<EventEnvelope>();
  channel.onmessage = onEvent;
  void invoke<Snapshot>("subscribe", { channel }).then(onSnapshot);
}
