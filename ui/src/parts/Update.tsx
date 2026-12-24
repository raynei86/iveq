import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { call } from "../ipc/client";
import { tr } from "../lib/i18n";
import { forgetUpdate, startUpdate, type Updating, useLive } from "../lib/state";
import { Problem } from "./basics";

const KEY = "skipped-update";
const skipped = () => { try { return localStorage.getItem(KEY); } catch { return null; } };
const releasePage = () => void call("link_open", { link: "latest_release" });

function progress({ phase, done, total }: Updating) {
  const percent = total ? Math.floor((100 * done) / total) : null;
  return phase === "installing" ? tr("Installing…") : percent === null ? tr("Downloading…") : tr("Downloading… {percent}%", { percent });
}

/** The button that installs the newer version, or how far that is. `children` go in the same row. */
export function UpdateButton({ children }: { children?: React.ReactNode }) {
  const { update } = useLive();
  const failed = update?.phase === "failed";
  return (
    <>
      <Problem>{update?.error}</Problem>
      <div className="row">
        {children}
        {failed && <button className="quiet" onClick={releasePage}>{tr("Download it yourself")}</button>}
        {update && !failed
          ? <span role="status">{progress(update)}</span>
          : <button onClick={() => void startUpdate()}>{tr("Update and restart")}</button>}
      </div>
    </>
  );
}

/** Follows an update to the other screens, and covers the window while it installs. */
export function UpdateStatus({ shelf }: { shelf: boolean }) {
  const { update } = useLive();
  if (!update) return null;
  if (update.phase === "installing") return <Installing />;
  // The shelf shows it beside the button.
  if (shelf) return null;
  return (
    <section className="update-status" role="status">
      {update.phase === "failed" ? <>
        <Problem>{update.error}</Problem>
        <button className="quiet" onClick={releasePage}>{tr("Download it yourself")}</button>
        <button className="quiet" onClick={forgetUpdate}>{tr("Close")}</button>
      </> : progress(update)}
    </section>
  );
}

/** The books are closed, so there is nothing to do but wait. */
function Installing() {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => { box.current!.showModal(); }, []);
  // A browser closes a dialog on the second Escape, whatever the page says.
  return <dialog ref={box} className="installing" aria-label={tr("Installing…")} onCancel={(e) => e.preventDefault()} onClose={() => box.current?.showModal()}><p>{tr("Installing…")}</p></dialog>;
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
