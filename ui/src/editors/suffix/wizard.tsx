// ✚ New random suffix: the one-page wizard.

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { IdBox, TextBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { State } from "./shared";

/** A suffix with a name, starting with the enchantments of another (the one open is filled
 *  in). */
export function NewSuffix(p: WizardProps & { st: State }) {
  const [name, setName] = useState("");
  const [like, setLike] = useState(p.openId ?? 0);
  const w = useWizard("suffix", p);
  return (
    <Wizard
      noun="random suffix"
      name={name}
      w={w}
      p={p}
      blocker={name.trim() === "" ? "Give it a name" : null}
      after="Its enchantments are changed in the editor afterwards; items get it from their Random suffix list (the item editor, Stats)."
      onCreate={() => w.create({ name, like })}
    >
      <FieldRow name="Name" help={'What the name of an item that rolls it ends with: "of the Owl".'}>
        <TextBox value={name} onChange={setName} />
      </FieldRow>
      <FieldRow name="Gives the same as" help="A suffix whose enchantments the new one starts with. None = it starts with none.">
        <IdBox value={like} onChange={setLike} lookup={p.st.dbc.suffixes} />
      </FieldRow>
    </Wizard>
  );
}
