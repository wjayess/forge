// ✚ New condition: the one-page wizard (what it checks, as the editor draws it). One checking
// exactly the same already exists: it offers that one instead of making a copy (the table
// can't hold two alike).

import { useState } from "react";
import { Check, CHECK_COLUMNS } from "../../data/conditions";
import type { WizardProps } from "../../editor/spec";
import { useWizard, Wizard } from "../../editor/wizard";
import { EditMark } from "../../kit/basics";
import { CheckFields, CheckHost } from "./check";
import { State } from "./shared";

/** Where a new condition starts: "Has done a quest", the most common check. */
const START: Check = [8, 0, 0, 0, 0, 0];

export function NewCondition(p: WizardProps & { st: State }) {
  const [check, setCheck] = useState<Check>(START);
  const w = useWizard("condition", p);
  const conds = p.st.conds;
  const other = conds?.sameAs(check, 0) ?? null;
  const h: CheckHost | null = conds && {
    conds,
    get: (col) => check[CHECK_COLUMNS.indexOf(col)],
    set: (col, v) => setCheck((c) => c.map((x, k) => (CHECK_COLUMNS[k] === col ? v : x)) as Check),
  };
  return (
    <Wizard
      noun="condition"
      name={conds?.say(check) ?? ""}
      w={w}
      p={p}
      blocker={!h ? "Waiting for forge's conditions…" : other !== null ? `Condition ${other} already checks exactly this` : null}
      before={
        other !== null && (
          <span className="row">
            Condition {other}
            <EditMark hover={`Open condition ${other} in the condition editor instead`} onClick={() => p.onDone(other)} />
            already checks exactly this.
          </span>
        )
      }
      after="Anything that names a condition (loot, gossip, AI events, script steps, quests) then picks it by its id."
      onCreate={() => w.create({ check })}
    >
      {h && <CheckFields h={h} />}
    </Wizard>
  );
}
