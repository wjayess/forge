// ✚ New enchantment: the one-page wizard.

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { IdBox, TextBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { State } from "./shared";

/** An enchantment with a tooltip line, starting as a copy of another (the one open is
 *  filled in). */
export function NewEnchant(p: WizardProps & { st: State }) {
  const [name, setName] = useState("");
  const [like, setLike] = useState(p.openId ?? 0);
  const w = useWizard("enchant", p);
  return (
    <Wizard
      noun="enchantment"
      name={name}
      w={w}
      p={p}
      blocker={name.trim() === "" ? "Give it a tooltip line" : null}
      after="What it does is changed in the editor afterwards; items get it from a random suffix that gives it."
      onCreate={() => w.create({ name, like })}
    >
      <FieldRow name="Tooltip line" help={'What an item with it says on its tooltip: "+3 Intellect".'}>
        <TextBox value={name} onChange={setName} />
      </FieldRow>
      <FieldRow name="Does the same as" help="An enchantment whose effects, glow and flags the new one starts with. None = it starts with none.">
        <IdBox value={like} onChange={setLike} lookup={p.st.dbc.enchants} />
      </FieldRow>
    </Wizard>
  );
}
