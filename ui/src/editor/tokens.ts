import { fromApp, tr } from "../lib/i18n";
import { type Extension, type Range } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";

/** Finds tokens for display only. Validation always happens in Rust. */
export const TOKEN = /\[\[(\/?)TAG_(\d{2,})(\/?)\]\]/g;

export interface FoundToken { from: number; to: number; id: string; role: "open" | "close" | "void" }

export function findTokens(text: string): FoundToken[] {
  return [...text.matchAll(TOKEN)]
    .filter((m) => !(m[1] && m[3]))
    .map((m) => ({ from: m.index, to: m.index + m[0].length, id: m[2]!, role: m[1] ? "close" : m[3] ? "void" : "open" }));
}

class Badge extends WidgetType {
  constructor(readonly id: string, readonly role: FoundToken["role"], readonly label: string) { super(); }
  override eq(o: Badge) { return o.id === this.id && o.role === this.role && o.label === this.label; }
  toDOM() {
    const el = document.createElement("span");
    el.className = `tok tok-${this.role}`;
    el.textContent = this.role === "open" ? `${this.label}‹` : this.role === "close" ? "›" : this.label;
    el.setAttribute("aria-label", this.role === "close" ? tr("end of {label}", { label: this.label }) : this.label);
    return el;
  }
  override ignoreEvent() { return false; }
}

/** Shows tokens as badges that the cursor and deletion treat as one character. */
export function tokenBadges(labels: Record<string, string> = {}): Extension {
  const build = (view: EditorView): DecorationSet => {
    const out: Range<Decoration>[] = findTokens(view.state.doc.toString()).map((t) =>
      Decoration.replace({ widget: new Badge(t.id, t.role, labels[t.id] ?? fromApp("style")) }).range(t.from, t.to));
    return Decoration.set(out);
  };
  const plugin = ViewPlugin.fromClass(
    class {
      deco: DecorationSet;
      constructor(view: EditorView) { this.deco = build(view); }
      update(u: ViewUpdate) { if (u.docChanged) this.deco = build(u.view); }
    },
    { decorations: (p) => p.deco },
  );
  return [plugin, EditorView.atomicRanges.of((v) => v.plugin(plugin)?.deco ?? Decoration.none)];
}
