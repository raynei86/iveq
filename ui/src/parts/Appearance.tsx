import { type Key, tr } from "../lib/i18n";
import { LOOKS, setLook, SIZES, useLook } from "../lib/look";
import { Drawer } from "./basics";

const NAMES = { theme: "Colours", font: "Letters", width: "Width of the text" } as const;

export function Appearance({ close }: { close: () => void }) {
  const look = useLook();
  const at = SIZES.indexOf(look.size);
  return (
    <Drawer slim title={tr("Appearance")} onClose={close}>
      <fieldset>
        <legend>{tr("Size of the text")}</legend>
        <div className="row">
          <button aria-label={tr("Smaller text")} disabled={at === 0} onClick={() => setLook({ size: SIZES[at - 1]! })}>A−</button>
          <span role="status">{look.size}%</span>
          <button aria-label={tr("Larger text")} disabled={at === SIZES.length - 1} onClick={() => setLook({ size: SIZES[at + 1]! })}>A+</button>
        </div>
      </fieldset>
      {(["theme", "font", "width"] as const).map((k) => (
        <fieldset key={k}>
          <legend>{tr(NAMES[k])}</legend>
          {(Object.entries(LOOKS[k]) as [string, Key][]).map(([id, name]) => (
            <label className="tick" key={id}><input type="radio" name={k} checked={look[k] === id} onChange={() => setLook({ [k]: id })} /><span>{tr(name)}</span></label>
          ))}
        </fieldset>
      ))}
      <p className="hint">{tr("Size, letters and width apply to the Reader view.")}</p>
    </Drawer>
  );
}
