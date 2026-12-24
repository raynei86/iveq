import { call } from "../ipc/client";

/** The kind of error and where in iveq's own code it happened. Its message may quote a book. */
export function faultOf(e: unknown) {
  const { name, stack } = e instanceof Error ? e : { name: "Error", stack: "" };
  return { kind: name, places: (stack ?? "").match(/[\w.-]+\.js:\d+:\d+/g)?.slice(0, 5) ?? [] };
}

/** Errors in the page go into the log, each only once. */
export function watchFaults() {
  const seen = new Set<string>();
  const note = (e: unknown) => {
    // An answer from the app core is in the log already.
    if (!(e instanceof Error)) return;
    const f = faultOf(e), id = JSON.stringify(f);
    if (seen.has(id) || seen.size > 20) return;
    seen.add(id);
    void call("log_page", f).catch(() => undefined);
  };
  window.addEventListener("error", (e) => note(e.error));
  window.addEventListener("unhandledrejection", (e) => note(e.reason));
}
