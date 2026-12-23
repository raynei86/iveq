import { tr } from "../lib/i18n";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { ReaderPicture } from "../bindings";
import { call } from "../ipc/client";

/** An illustration. Its space is kept free, so the text never jumps when it loads. */
export function Picture({ book, p }: { book: string; p: ReaderPicture }) {
  const box = useRef<HTMLElement>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    const seen = new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) setNear(true); }, { root: box.current!.closest(".content"), rootMargin: "1500px 0px" });
    seen.observe(box.current!);
    return () => seen.disconnect();
  }, []);
  const q = useQuery({ queryKey: ["picture", book, p.file], enabled: near, gcTime: 60_000, queryFn: () => call("picture_get", { file: p.file }) });
  return (
    <figure ref={box} className="picture" style={{ aspectRatio: `${p.width} / ${p.height}`, maxWidth: `min(100%, ${p.width}px, ${(90 * p.width) / p.height}vh)` }}>
      {q.data ? <img src={q.data} alt={tr("Illustration")} /> : q.error && <span className="hint">{tr("This picture could not be shown.")}</span>}
    </figure>
  );
}
