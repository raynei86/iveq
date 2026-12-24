/** Whether a key press belongs to a field or an open panel, so shortcuts leave it alone. */
export function elsewhere(e: KeyboardEvent) {
  const t = e.target instanceof Element ? e.target : null;
  return e.defaultPrevented || e.isComposing || !!document.querySelector("dialog[open]") || !!t?.closest("input:not([type=checkbox], [type=radio]), textarea, select, [contenteditable=true], [role=menu]");
}
/** Ctrl, or Command on a Mac, where Ctrl+F moves the cursor. */
export const command = (e: KeyboardEvent) => (/Mac/.test(navigator.platform) ? e.metaKey : e.ctrlKey) && !e.altKey && !e.shiftKey;
/** No modifier, except the one that some keyboards need to type a bracket. */
export const plain = (e: KeyboardEvent) => e.getModifierState("AltGraph") || !(e.ctrlKey || e.metaKey || e.altKey);
