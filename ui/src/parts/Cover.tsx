import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { call } from "../ipc/client";

/** The cover on a card, once the card is near the window. Nothing if there is none. */
export function Cover({ book }: { book: string }) {
  const spot = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState(false);
  const [broken, setBroken] = useState(false);
  // Shown at once when coming back to the shelf. Asked for again, as the book may have been restored.
  const q = useQuery({ queryKey: ["cover", book], enabled: near, staleTime: 0, gcTime: Infinity, queryFn: () => call("cover_get", { projectId: book }) });
  useEffect(() => {
    const seen = new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) setNear(true); }, { rootMargin: "400px 0px" });
    seen.observe(spot.current!);
    return () => seen.disconnect();
  }, []);
  // The title is beside it, so the picture says nothing new.
  return <><span ref={spot} className="cover-spot" />{q.data && !broken && <img className="cover" src={q.data} alt="" onError={() => setBroken(true)} />}</>;
}
