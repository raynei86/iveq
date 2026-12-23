import { tr } from "../lib/i18n";
import { useTarget } from "../lib/target";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { EditorState, Prec } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { type Ref, useEffect, useImperativeHandle, useRef } from "react";
import { tokenBadges } from "./tokens";

export interface FieldHandle { insert: (make: (selected: string) => string) => void; replace: (text: string) => void }
interface Props {
  text: string;
  labels: Record<string, string>;
  onChange: (text: string) => void;
  onSave: () => void;
  onSaveAndApprove: () => void;
  onLeave: () => void;
  ref: Ref<FieldHandle>;
}

/** Edits one passage. Formatting shows as badges; the text stays on one line. */
export function Field(props: Props) {
  const box = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView>(null);
  // The editor is made once; it always calls the newest handlers.
  const now = useRef(props);
  now.current = props;
  const lang = useTarget();
  useEffect(() => {
    const run = (f: () => void) => () => { f(); return true; };
    const v = new EditorView({
      parent: box.current!,
      state: EditorState.create({
        doc: props.text,
        selection: { anchor: props.text.length },
        extensions: [
          Prec.highest(keymap.of([
            { key: "Mod-Enter", run: run(() => now.current.onSaveAndApprove()) },
            { key: "Enter", run: run(() => now.current.onSave()) },
            { key: "Shift-Enter", run: () => true },
            { key: "Escape", run: run(() => now.current.onLeave()) },
          ])),
          history(),
          keymap.of([...historyKeymap, ...defaultKeymap]),
          EditorView.lineWrapping,
          EditorView.contentAttributes.of({ "aria-label": tr("Translation"), spellcheck: "true", lang }),
          // Pasted line breaks become spaces: a passage is one paragraph.
          EditorState.transactionFilter.of((tr) => {
            if (!tr.docChanged || tr.newDoc.lines === 1) return tr;
            const changes: { from: number; to: number; insert: string }[] = [];
            tr.changes.iterChanges((from, to, _a, _b, insert) => { changes.push({ from, to, insert: insert.toString().replace(/\s*\n\s*/g, " ") }); });
            const size = changes.reduce((n, c) => n + c.insert.length - (c.to - c.from), 0);
            const end = changes.at(-1)!;
            return { changes, selection: { anchor: end.to + size }, userEvent: "input.paste" };
          }),
          tokenBadges(props.labels),
          EditorView.updateListener.of((u) => { if (u.docChanged) now.current.onChange(u.state.doc.toString()); }),
        ],
      }),
    });
    view.current = v;
    v.focus();
    return () => v.destroy();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useImperativeHandle(props.ref, () => ({
    insert(make) {
      const v = view.current!;
      const { from, to } = v.state.selection.main;
      const insert = make(v.state.sliceDoc(from, to));
      v.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length } });
      v.focus();
    },
    replace(text) {
      const v = view.current!;
      v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: text }, selection: { anchor: Math.min(v.state.selection.main.head, text.length) } });
      v.focus();
    },
  }), []);
  return <div ref={box} className="field" />;
}
