import { tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { call } from "../ipc/client";

const KEY = "skipped-update";
const skipped = () => { try { return localStorage.getItem(KEY); } catch { return null; } };

/** Says once per version that there is a newer one. */
export function Update() {
  const found = useQuery({ queryKey: ["update"], queryFn: () => call("update_check", { asked: false }), refetchInterval: 24 * 60 * 60 * 1000, refetchIntervalInBackground: true });
  const [hidden, setHidden] = useState(skipped);
  const version = found.data?.version;
  if (!version || version === hidden) return null;
  const skip = () => { setHidden(version); try { localStorage.setItem(KEY, version); } catch { /* until iveq closes */ } };
  return (
    <section className="continue" role="status">
      <p>{tr("iveq {version} is available.", { version })}</p>
      <div className="row">
        <button className="quiet" onClick={skip}>{tr("Skip this version")}</button>
        <button onClick={() => void call("link_open", { link: "latest_release" })}>{tr("See what's new and download")}</button>
      </div>
    </section>
  );
}
