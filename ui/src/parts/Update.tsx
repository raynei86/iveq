import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { AppError } from "../bindings";
import { call } from "../ipc/client";
import { fromApp, tr } from "../lib/i18n";
import { useLive } from "../lib/state";
import { Problem, useAction } from "./basics";

const KEY = "skipped-update";
const skipped = () => { try { return localStorage.getItem(KEY); } catch { return null; } };
const releasePage = () => void call("link_open", { link: "latest_release" });

/** Downloads and installs the newer version. `children` go in the same row. */
export function UpdateButton({ children }: { children?: React.ReactNode }) {
  const act = useAction();
  const { update } = useLive();
  // Stays busy once it has worked, until iveq starts again.
  const [done, setDone] = useState(false);
  // The app's own words: those for the error code are about translation services.
  const [failed, setFailed] = useState<string | null>(null);
  const install = () => act.run(async () => {
    setFailed(null);
    try {
      await call("update_install", {});
      setDone(true);
    } catch (e) { setFailed(fromApp((e as AppError).message)); }
  });
  const percent = update?.total ? Math.floor((100 * update.done) / update.total) : null;
  return (
    <>
      <Problem>{failed}</Problem>
      <div className="row">
        {children}
        {failed && <button className="quiet" onClick={releasePage}>{tr("Download it yourself")}</button>}
        {act.busy || done
          ? <span role="status">{done || percent === 100 ? tr("Installing…") : percent === null ? tr("Downloading…") : tr("Downloading… {percent}%", { percent })}</span>
          : <button onClick={() => void install()}>{tr("Update and restart")}</button>}
      </div>
    </>
  );
}

/** Says once per version that there is a newer one. */
export function Update() {
  const found = useQuery({ queryKey: ["update"], queryFn: () => call("update_check", { asked: false }), refetchInterval: 24 * 60 * 60 * 1000, refetchIntervalInBackground: true });
  const [hidden, setHidden] = useState(skipped);
  const version = found.data?.version;
  if (!version || version === hidden) return null;
  const skip = () => { setHidden(version); try { localStorage.setItem(KEY, version); } catch { /* until iveq closes */ } };
  const skipButton = <button className="quiet" onClick={skip}>{tr("Skip this version")}</button>;
  return (
    <section className="continue" role="status">
      <p>{tr("iveq {version} is available.", { version })}</p>
      {found.data?.canInstall
        ? <UpdateButton><button className="quiet" onClick={releasePage}>{tr("What's new")}</button>{skipButton}</UpdateButton>
        : <div className="row">{skipButton}<button onClick={releasePage}>{tr("See what's new and download")}</button></div>}
    </section>
  );
}
