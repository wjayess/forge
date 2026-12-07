// The gameobject editor's Loot tab: a chest's or fishing node's loot table, edited in place.

import { int, setInt } from "../../data/record";
import { MoneyBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { LootBox } from "../../lists/loot";
import { C, host, Names, setRow, State, T } from "./shared";

export function Loot({ c, n, st }: { c: C; n: Names; st: State }) {
  const ref = c.rowOf(T);
  if (!ref) return null;
  const r = ref.row;
  const t = n.byType.get(int(r, "type"));
  if (!t?.loot) {
    return <div className="weak">{`A ${n.typeName(int(r, "type")).toLowerCase()} has no loot (only chests, fishing nodes and fishing holes do).`}</div>;
  }
  const col = t.loot;
  const max = (k: string) => c.loaded.record.limits[`${T}.${k}`]?.[1];
  return (
    <>
      <LootBox
        h={host(c, st)}
        kind="go_loot"
        column={col}
        title="Loot table"
        help="What opening it gives (gameobject_loot_template): a chest's, a node's or a fishing pool's contents. Custom = its own table; Shared… = a table other objects use too (a change asks whether it's for all of them)."
        row={r}
        setColumn={(id) => setRow(c, (x) => setInt(x, col, id))}
      />
      {t.type === 3 && (
        <div className="grid">
          <FieldRow name="Gold" help="Money in the chest, picked at random between the two amounts each time it fills.">
            <span className="row wrap">
              <MoneyBox value={int(r, "mingold")} max={max("mingold")} onChange={(v) => setRow(c, (x) => setInt(x, "mingold", v))} />
              to
              <MoneyBox value={int(r, "maxgold")} max={max("maxgold")} onChange={(v) => setRow(c, (x) => setInt(x, "maxgold", Math.max(v, int(x, "mingold"))))} />
            </span>
          </FieldRow>
        </div>
      )}
    </>
  );
}
