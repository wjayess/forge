// ✚ New display: the one-page wizard.

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { IdBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { Names } from "./shared";

/** A new display is a copy of one (as a look of its own), optionally on another model, or a
 *  plain one on a model. The open display, else the one the creature selected in the world
 *  wears, is the copy to start from. */
export function NewDisplay(p: WizardProps & { n: Names }) {
  const selected = p.app.selection?.kind === "creature" ? p.app.selection.display : 0;
  const [base, setBase] = useState(p.openId ?? selected);
  const [model, setModel] = useState(0);
  const w = useWizard("display", p);
  const blocker = base === 0 && model === 0 ? "Pick a display to copy or a model" : null;
  // Named by its model, as the list names a display.
  const label = p.n.models.name(model) ?? p.n.displays.name(base)?.split(" · ")[0] ?? "";
  return (
    <Wizard noun="display" name={label} w={w} p={p} blocker={blocker} after="Its look, voice and sizes are set in the editor afterwards." onCreate={() => w.create({ base, model, label: label || "copy" })}>
      <FieldRow name="Copy of" help="The display it starts as: its model, skins, size, click voice, humanoid look (as a look of its own, so changing it never changes the original) and server values. 0 = start plain, on the model below. The display open in the editor, else the one the creature selected in the world wears, is filled in.">
        <IdBox value={base} onChange={setBase} lookup={p.n.displays} />
      </FieldRow>
      <FieldRow name="Model" help="Its model, if not the copied display's. Needed when it copies nothing. 0 = the copied display's.">
        <IdBox value={model} onChange={setModel} lookup={p.n.models} />
      </FieldRow>
    </Wizard>
  );
}
