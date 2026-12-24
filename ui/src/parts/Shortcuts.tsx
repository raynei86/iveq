import { type Key, tr } from "../lib/i18n";
import type { ViewMode } from "../bindings";
import { Drawer } from "./basics";

const READING: [string, Key][] = [
  ["Space", "One page down"], ["Shift+Space", "One page up"], ["[ ]", "Previous or next chapter"], ["Ctrl+F", "Find in the book"], ["B", "Bookmark the open passage, or the one at the top"], ["F11", "Full screen on or off"], ["?", "Show this list"],
];
const KEYS: [string, Key][] = [
  ["↑ ↓", "Move between passages"], ["Enter", "Edit the passage"], ["N", "Next problem"], ["C", "Comment"], ["A", "Approve this part and go on"],
  ["T", "Translate the passage or the marked words again"], ["R", "Translate this part again"], ["Q", "Ask AI about the passage or the marked words"], ["B", "Bookmark, or remove it"], ["G", "Add the marked words to the glossary"], ["F", "Find this line elsewhere"], ["Ctrl+F", "Find the marked text"], ["[ ]", "Previous or next chapter"], ["?", "Show this list"],
];
const EDITING: [string, Key][] = [["Enter", "Save"], ["Ctrl+Enter", "Save and approve this part"], ["Esc", "Stop editing and keep a draft"], ["Ctrl+Z", "Undo"]];


const Table = ({ of }: { of: [string, Key][] }) => <dl className="keys">{of.map(([k, what]) => <div key={k}><dt><kbd>{k}</kbd></dt><dd>{tr(what)}</dd></div>)}</dl>;

export function ShortcutList({ view }: { view: ViewMode }) {
  return <>{view === "reader" ? <Table of={READING} /> : <><h3>{tr("On a passage")}</h3><Table of={KEYS} /><h3>{tr("While editing")}</h3><Table of={EDITING} /></>}<p className="hint">{tr("On a Mac, use Command instead of Ctrl.")}</p></>;
}

export function Shortcuts({ view, close }: { view: ViewMode; close: () => void }) {
  return <Drawer title={tr("Keyboard shortcuts")} onClose={close}><ShortcutList view={view} /></Drawer>;
}
