// The quest editor's General tab: its own pieces.
//
// Rewards copy Blizzard's process (data/questRewards.ts): the designer picks the quest's
// Importance and the XP and level-60 money follow Blizzard's tables.

import { int, rows, setInt } from "../../data/record";
import * as R from "../../data/questRewards";
import { Choice, Option, options } from "../../kit/boxes";
import { C, Id, Names, row, setRow, State, TRIGGERS } from "./shared";

/** Importance: the step Blizzard's designers picked, which sets the XP and the level-60 money. */
export function Importance({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const t = n.rewards;
  const [level, xp] = [int(r, "QuestLevel"), int(r, "RewXP")];
  if (R.xp(t, level, 1) === null)
    return (
      <span className="row">
        {`${xp} XP`}
        <span className="weak">{`(no Blizzard table for level ${level}: set it in Advanced)`}</span>
      </span>
    );
  const now = R.stepOf(t, level, xp);
  const l = R.like(t, R.shapeOf(r, rows(c.rec, TRIGGERS).length > 0, n.ledTo.has(c.loaded.id)));
  const options: Option[] = R.STEPS.map(([, hover], s) => ({ value: s, label: `${R.stepName(s)} · ${R.xp(t, level, s) ?? 0} XP`, hover }));
  if (now === null) options.push({ value: -1, label: `Unusual: ${xp} XP`, color: "var(--amber)", off: "Kept until another is picked" });
  return (
    <span title={`Blizzard's ${l.what}: ${R.top(l)}`}>
      <Choice
        value={now ?? -1}
        options={options}
        onChange={(s) =>
          setRow(c, (x) => {
            const [v, m] = [R.xp(t, level, s), R.maxLevelMoney(t, level, s)];
            if (v === null || m === null) return;
            setInt(x, "RewXP", v);
            setInt(x, "RewMoneyMaxLevel", m);
          })
        }
      />
    </span>
  );
}

export function Zone({ c, st }: { c: C; st: State }) {
  const r = row(c);
  if (!r) return null;
  const z = int(r, "ZoneOrSort");
  return (
    <span className="row">
      <Choice width={110} value={z < 0 ? 1 : 0} options={options([[0, "Zone"], [1, "Category"]])} onChange={(k) => (k === 1) !== z < 0 && setRow(c, (x) => setInt(x, "ZoneOrSort", -z))} />
      <Id c={c} col="ZoneOrSort" lookup={z < 0 ? st.dbc.questSorts : st.dbc.zones} negative={z < 0} />
    </span>
  );
}
