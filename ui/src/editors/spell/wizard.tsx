// ✚ New spell: the one-page wizard.

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { IdBox, TextBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { State } from "./shared";

/** A spell with a name, starting as a copy of another (the one open is filled in). */
export function NewSpell(p: WizardProps & { st: State }) {
  const [name, setName] = useState("");
  const [like, setLike] = useState(p.openId ?? 0);
  const w = useWizard("spell", p);
  return (
    <Wizard
      noun="spell"
      name={name}
      w={w}
      p={p}
      blocker={name.trim() === "" ? "Give it a name" : null}
      after="What it does is changed in the editor afterwards. Something has to cast it: an item, an enchantment, a creature's spell list or a trainer."
      onCreate={() => w.create({ name, like })}
    >
      <FieldRow name="Name" help="What the game calls it: on its tooltip, in the spellbook and in the combat log.">
        <TextBox value={name} onChange={setName} />
      </FieldRow>
      <FieldRow name="Does the same as" help="A spell the new one starts as a copy of: its effects, costs, times, look and every other value. None = an empty spell that does nothing yet.">
        <IdBox value={like} onChange={setLike} lookup={p.st.dbc.spells} />
      </FieldRow>
    </Wizard>
  );
}
