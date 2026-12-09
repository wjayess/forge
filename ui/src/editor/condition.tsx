// A condition id field, the same everywhere (loot and vendor rows, gossip, AI events, script
// steps, quests, gameobject settings, other conditions): an id box named by what the condition
// checks, with ✏ into the Conditions editor and "✚ New condition…" in its search.
//
//   <ConditionBox value={id} onChange={set} from={conditionFrom("npc_vendor", row, "condition_id", "Hogger")} />
//
// `from` is the row the field is in: opened by ✏, the Conditions editor can then save a
// changed condition as a copy just for that row, or point the row at an identical one.

import { Row, rowToWire, WireRow } from "../data/record";
import { useConditions } from "../data/conditions";
import { TARGETS } from "../data/targets";
import { IdBox, Lookup } from "../kit/boxes";

/** The row a condition was opened from: its table, the row as forge has it, the column naming
 *  the condition, and what the row is in words ("Hogger's kill loot"). */
export type ConditionFrom = { table: string; row: WireRow; column: string; name: string };

/** What a condition field's ✏ opens the Conditions editor with. */
export const conditionFrom = (table: string, row: Row, column: string, name: string): { from: ConditionFrom } => ({
  from: { table, row: rowToWire(row), column, name },
});

/** Before forge's list of conditions has come: the id is named "…" (not "not found"), and ✏
 *  still opens the editor. */
const waiting = (id: number) => new Lookup(id ? [[id, "…"]] : [], TARGETS.condition);

export function ConditionBox(p: { value: number; onChange: (v: number) => void; from?: { from: ConditionFrom }; max?: number }) {
  const conds = useConditions();
  return <IdBox value={p.value} lookup={conds?.lookup ?? waiting(p.value)} min={0} max={p.max ?? 16777215} openWith={p.from} onChange={p.onChange} />;
}
