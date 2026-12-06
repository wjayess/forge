// A creature's weapons, edited in place (creature_equip_template, named by its equipment_id):
// one row per weapon set, each spawn picking a set by its chance. Saved with the creature like
// its loot lists (listsAttachment), with Custom │ Shared… and the shared question.
//
//   <WeaponsBox h={host} row={row} setColumn={…} />

import { int, newRow, Row, rows, rowsMut, setInt } from "../data/record";
import { EditMark } from "../kit/basics";
import { IdBox, NumberBox } from "../kit/boxes";
import { Col, ListBox } from "../kit/layout";
import { editTop, Host, kindBlockers, ListWaiting, SourceHeader, update, useTopList } from "./loot";

const KIND = "equipment";
const TABLE = "creature_equip_template";
const COLUMN = "equipment_id";
const HANDS: [string, string, string][] = [
  ["item1", "Main hand", "The item in its right hand. A weapon here lets players disarm it. 0 = empty-handed."],
  ["item2", "Off hand", "The item in its left hand: a shield, an off-hand item or a weapon. A weapon here makes it dual-wield. 0 = empty."],
  ["item3", "Ranged", "A bow, gun, crossbow or thrown weapon, shown on its back. 0 = none."],
];

export const WEAPONS_HELP =
  "What it holds (creature_equip_template). Only the kind of item counts on the server, never its stats: a weapon in the off hand makes it dual-wield (off hand at half damage); a main-hand weapon lets players disarm it. With several sets each spawn picks one by their chances. Custom = its own; Shared… = another creature's, shared (a change then asks whether it's for all of them or just this one).";

const empty = (r: Row) => HANDS.every(([c]) => int(r, c) === 0);
kindBlockers.set(KIND, (d) => (rows(d, TABLE).some(empty) ? "Pick an item in the empty weapon set (Combat › Weapons)" : null));

export function WeaponsBox(p: { h: Host; row: Row; setColumn(id: number): void }) {
  const { h } = p;
  const current = Math.max(0, int(p.row, COLUMN));
  const { a, failed } = useTopList(h, KIND, current);
  if (!a) return <ListWaiting title="Weapons" failed={failed} />;
  const sets = rows(a.edit, TABLE);
  const several = sets.length > 1;
  const edit = (fn: (list: Row[]) => void) => void editTop(h, KIND, "Weapon set", (d) => fn(rowsMut(d, TABLE)));
  const columns: Col[] = HANDS.map(([, heading, help]) => ({ heading, help, fill: true }));
  if (several) columns.push({ heading: "Chance", help: "How likely this set is, against the others' chances (100 and 100 = half each)." });
  return (
    <ListBox
      title="Weapons"
      help={WEAPONS_HELP}
      header={
        <SourceHeader
          h={h}
          kind={KIND}
          a={a}
          current={current}
          what="weapon set"
          onPick={(id) => {
            update(h.c.setSide, (st) => ({ ...st, lists: st.lists.filter((x) => x.loaded.kind !== KIND) }));
            p.setColumn(id);
          }}
        />
      }
      columns={columns}
      rows={sets.map((r, i) => {
        const cells = HANDS.map(([c]) => {
          const v = int(r, c);
          return (
            <span className="row nowrap" key={c}>
              <IdBox value={v} lookup={h.items} onChange={(x) => edit((list) => setInt(list[i], c, x))} />
              {v > 0 && <EditMark hover="Open it in the item editor" onClick={() => h.openItem(v)} />}
            </span>
          );
        });
        if (several) {
          cells.push(
            <span className="row nowrap" key="chance">
              <NumberBox value={int(r, "probability")} min={0} max={16777215} onChange={(x) => edit((list) => setInt(list[i], "probability", x))} />
            </span>,
          );
        }
        return cells;
      })}
      empty="Empty-handed"
      addHover="Add a weapon set (each spawn picks one by their chances)"
      onAdd={() =>
        edit((list) => {
          const fresh = newRow(a.edit, TABLE, { entry: a.loaded.id, probability: 100 });
          if (fresh) list.push(fresh);
        })
      }
      onRemove={(is) => edit((list) => is.forEach((i) => list.splice(i, 1)))}
    />
  );
}
