// ✚ New faction: the one-page wizard.

import { useState } from "react";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { Check, IdBox, TextBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { Names, State } from "./shared";

/** A faction with one template: its name, its parent, a place in the reputation list or not,
 *  and the template it reacts like. The template the creature selected in the world is of is
 *  filled in. */
export function NewFaction(p: WizardProps & { n: Names; st: State }) {
  const selected = p.app.selection?.kind === "creature" ? p.app.selection.faction : 0;
  const [name, setName] = useState("");
  const [parent, setParent] = useState(0);
  const [reputation, setReputation] = useState(false);
  const [like, setLike] = useState(selected);
  const w = useWizard("faction", p);
  const full = p.n.places.size >= 64;
  return (
    <Wizard
      title="New faction"
      noun="faction"
      w={w}
      p={p}
      blocker={name.trim() === "" ? "Give it a name" : null}
      after="Who starts at what standing, and its enemies and friends, are set in the editor afterwards."
      idHelp="Its id: the next free one, taken again when it's created."
      onCreate={() => w.create({ name, parent, reputation, like })}
    >
      <FieldRow name="Name" help="What players see: in the reputation list, and on a creature of it.">
        <TextBox value={name} onChange={setName} />
      </FieldRow>
      <FieldRow name="Part of" help="The faction it's listed under in the reputation list (Alliance, Steamwheedle Cartel…). 0 = none.">
        <IdBox value={parent} onChange={setParent} lookup={p.n.factions} />
      </FieldRow>
      <FieldRow name="In the reputation list" help="Whether players have a standing with it. It takes the first free place in the list.">
        <Check value={reputation} disabled={full} title={full ? "The list is full" : undefined} onChange={setReputation} />
      </FieldRow>
      <FieldRow name="Reacts like" help="A template whose reactions its own first template copies: who it belongs to, is friendly and hostile to, its enemies and friends. 0 = a plain one that never starts a fight. The template of the creature selected in the world is filled in.">
        <IdBox value={like} onChange={setLike} lookup={p.st.reactions.lookup} />
      </FieldRow>
    </Wizard>
  );
}
