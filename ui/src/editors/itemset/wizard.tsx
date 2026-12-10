// ✚ New item set: the one-page wizard.

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { IdBox, TextBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { Names, State } from "./shared";

/** A set with a name and, when wanted, its first piece: the item whose Set field the window
 *  was opened from is filled in. */
export function NewItemSet(p: WizardProps & { n: Names; st: State }) {
  const [name, setName] = useState("");
  const [piece, setPiece] = useState(p.st.piece);
  const w = useWizard("itemset", p);
  const from = p.n.item(piece);
  return (
    <Wizard
      noun="item set"
      name={name}
      w={w}
      p={p}
      blocker={name.trim() === "" ? "Give it a name" : null}
      after="Its other pieces and its bonuses are set in the editor afterwards."
      onCreate={() => w.create({ name, piece })}
    >
      <FieldRow name="Name" help="What the tooltip of each piece calls the set.">
        <TextBox value={name} onChange={setName} />
      </FieldRow>
      <FieldRow
        name="First piece"
        help="An item to start the set with: its Set becomes the new set. 0 = none yet."
        under={from && from.set !== 0 ? <span className="amber">{`It's in ${p.n.setName(from.set)} now: it leaves that set.`}</span> : undefined}
      >
        <IdBox value={piece} onChange={setPiece} lookup={p.n.items} />
      </FieldRow>
    </Wizard>
  );
}
