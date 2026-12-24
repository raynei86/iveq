import { joined, tr } from "../lib/i18n";
import { useEffect, useRef, useState } from "react";
import type { ChapterNode, ChunkView } from "../bindings";
import { call } from "../ipc/client";
import { client, explain, useRows } from "../lib/state";
import { remember } from "../lib/place";
import { Problem, useAction } from "../parts/basics";
import { asking } from "./asking";
import type { NewTerm } from "./Glossary";
import { earlierRow, marked, markedIn, nextChapter, nextRow, spoken, STATUS } from "./logic";
import { type Mode, refresh, Row } from "./Row";

/** Without marked words, the form for a new term is empty. */
const NOTHING: NewTerm = { text: "", source: true };

interface Props {
  book: string; chapter: string; target: string | null; visit: number; tree: ChapterNode[]; retrying: string[];
  /** Says which part the person is in. */
  onPart: (id: string | null) => void;
  show: (chapter: string, paragraph?: string | null) => void; retry: (ids: string[]) => void; find: (text: string | null) => void; addTerm: (t: NewTerm) => void; help: () => void;
}

export function Chapter({ book, chapter, target, visit, tree, retrying, onPart, show, retry, find, addTerm, help }: Props) {
  const q = useRows(book, chapter);
  const [active, setActive] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>("read");
  const box = useRef<HTMLDivElement>(null);
  const act = useAction();
  const parts = q.data;
  const rows = parts?.flatMap((k) => k.paragraphs) ?? [];
  const at = Math.max(0, rows.findIndex((r) => r.id === active));
  const current = rows[at]?.id ?? null;
  const part = parts?.find((k) => k.paragraphs.some((p) => p.id === current));

  const partId = part?.id ?? null;
  useEffect(() => { onPart(partId); }, [partId, onPart]);

  const read = rows.find((r) => r.id === active && r.translatedText !== null)?.id;
  useEffect(() => { if (read) remember(book, read); }, [book, read]);

  const focus = (id: string | null | undefined, m: Mode = "read") => {
    if (!id) return;
    setActive(id);
    setMode(m);
    const el = document.getElementById(id);
    el?.focus({ preventScroll: true });
    el?.scrollIntoView({ block: "nearest" });
  };
  // Opening a chapter goes to the asked-for passage, "next" to its first problem.
  const loaded = !!parts;
  useEffect(() => {
    if (!parts) return;
    const first = target === "next" ? nextRow(parts, null) : target;
    focus(first ?? parts[0]?.paragraphs[0]?.id);
    // A part opens with its heading in sight.
    if (parts.some((k) => k.paragraphs[0]?.id === first)) document.getElementById(first!)?.closest(".part")?.scrollIntoView({ block: "start" });
    if (!first) box.current?.closest(".content")?.scrollTo(0, 0);
  }, [loaded, chapter, target, visit]);

  const approve = async (k: ChunkView) => {
    if (k.status === "approved") await call("chunk_unapprove", { chunkId: k.id });
    else await call("chunk_approve", { chunkIds: [k.id] });
    await Promise.all(["rows", "tree", "book"].map((x) => client.invalidateQueries({ queryKey: [x] })));
  };
  const bookmark = (id: string, on: boolean) => void act.run(async () => { await call("bookmark_set", { paragraphId: id, on }); await refresh(); });
  const canApprove = (k: ChunkView) => ["translated", "qa_flagged_llm", "approved"].includes(k.status);
  const approveAndGoOn = async (k: ChunkView) => {
    await approve(k);
    const after = parts!.slice(parts!.indexOf(k) + 1).find((n) => n.status !== "approved");
    if (k.status !== "approved" && after) focus(after.paragraphs[0]?.id);
  };
  const next = () => {
    const row = nextRow(parts ?? [], current);
    if (row) return focus(row);
    const c = nextChapter(tree, chapter);
    if (c) return show(c, "next");
    const earlier = earlierRow(parts ?? [], current);
    if (earlier) focus(earlier);
    else act.setError(tr("There are no other problems."));
  };
  const turn = (by: number) => { const c = tree[tree.findIndex((x) => x.id === chapter) + by]; if (c) show(c.id); };

  // Single letters work only while a passage itself has the focus, never in a field.
  const keys = (e: React.KeyboardEvent) => {
    if (e.target !== document.getElementById(current ?? "") || e.ctrlKey || e.metaKey || e.altKey || e.nativeEvent.isComposing) return;
    const does: Record<string, (() => void) | undefined> = {
      ArrowDown: () => focus(rows[at + 1]?.id), ArrowUp: () => focus(rows[at - 1]?.id),
      Home: () => focus(rows[0]?.id), End: () => focus(rows.at(-1)?.id),
      Enter: () => setMode("edit"), n: next, "[": () => turn(-1), "]": () => turn(1), "?": help,
      q: current ? () => { asking.point(book, current, marked()); setMode("ask"); } : undefined,
      t: part && part.id !== chapter && rows[at]!.translatedText !== null ? () => setMode("redo") : undefined,
      b: current ? () => bookmark(current, !rows[at]!.bookmarked) : undefined,
      g: () => addTerm(markedIn() ?? NOTHING),
      f: () => find(marked() ?? spoken(rows[at]?.sourceText ?? "")),
      c: part && part.id !== chapter ? () => setMode("comment") : undefined,
      a: part && canApprove(part) ? () => void act.run(() => approveAndGoOn(part)) : undefined,
      r: part && canApprove(part) || part?.status === "qa_failed_deterministic" ? () => retry([part!.id]) : undefined,
    };
    const run = does[e.key.length === 1 ? e.key.toLowerCase() : e.key];
    if (run) { e.preventDefault(); run(); }
  };

  const approval = (k: ChunkView) => canApprove(k) && <button className={k.status === "approved" ? "" : "main"} disabled={act.busy || retrying.includes(k.id)} onClick={() => void act.run(() => approve(k))}>{k.status === "approved" ? tr("Take back approval") : tr("Approve")}</button>;

  if (q.error) return <Problem>{explain(q.error)}</Problem>;
  if (!parts) return null;
  return (
    <div className="workspace" ref={box} onKeyDown={keys}>
      <Problem>{act.error}</Problem>
      {parts.map((k, i) => (
        <section key={k.id} aria-label={tr("Part {n}", { n: i + 1 })} className={`part ${k.status}`}>
          <header>
            <h2>{tr("Part {n}", { n: i + 1 })}</h2>
            <span className="state">{retrying.includes(k.id) ? tr("Being translated again") : tr(STATUS[k.status])}</span>
            {k.staleReason && k.status !== "pending" && <span className="note">{tr("The glossary changed since")}</span>}
            {k.criticState === "error" && k.status === "translated" && <span className="note">{tr("The meaning was not checked")}</span>}
            <span className="grow" />
            {(canApprove(k) || k.status === "qa_failed_deterministic") && <button disabled={retrying.length > 0} onClick={() => retry([k.id])}>{tr("Translate again")}</button>}
            {approval(k)}
          </header>
          {k.paragraphs.map((p) => (
            <Row key={p.id} book={book} part={k} p={p} active={p.id === current} mode={p.id === current ? mode : "read"}
              find={(line) => find(line ?? marked() ?? spoken(p.sourceText))}
              addTerm={() => addTerm(markedIn() ?? NOTHING)}
              bookmark={() => bookmark(p.id, !p.bookmarked)}
              select={() => { setActive(p.id); setMode("read"); }}
              setMode={(m) => { setMode(m); if (m === "read") requestAnimationFrame(() => document.getElementById(p.id)?.focus({ preventScroll: true })); }}
              approve={async () => { if (k.status !== "approved") await approve({ ...k, status: "translated" }); }} />
          ))}
          {/* Again at the end, where the person is after reading the part. */}
          {canApprove(k) && <div className="part-end"><span className="hint">{joined([tr("Part {n}", { n: i + 1 }), k.status === "approved" && tr(STATUS[k.status])])}</span>{approval(k)}</div>}
        </section>
      ))}
      <footer className="turn"><button onClick={() => turn(-1)}>{tr("Previous chapter")}</button><button onClick={next}>{tr("Next problem")}</button><button onClick={() => turn(1)}>{tr("Next chapter")}</button></footer>
    </div>
  );
}
