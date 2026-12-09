// The quest editor's Rewards tab: the items, reputation, XP and money.
//
// XP and the level 60 money are Blizzard's amounts for the quest's importance; money
// is typed, with Suggest for what Blizzard's quests of the level usually gave
// (data/questRewards.ts).

import { int, rows, setInt } from "../../data/record";
import * as R from "../../data/questRewards";
import { Slots } from "../../editor/slots";
import { MoneyBox, moneyText } from "../../kit/boxes";
import { C, Names, range, row, setRow, TRIGGERS } from "./shared";

export const CHOICE: Slots = {
  title: "Choose one of",
  help: "Items offered as a reward: the player picks one of them.",
  n: 6,
  cols: ["RewChoiceItemId", "RewChoiceItemCount"],
  used: 2,
  full: "A quest offers at most 6 items to choose from",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many of it." },
  ],
};
export const GIVEN: Slots = {
  title: "Always given",
  help: "Items every player gets for turning it in.",
  n: 4,
  cols: ["RewItemId", "RewItemCount"],
  used: 2,
  full: "A quest gives at most 4 items",
  columns: [
    { heading: "Item", help: "The item.", fill: true },
    { heading: "Count", help: "How many of it." },
  ],
};
export const REPUTATION: Slots = {
  title: "Reputation",
  help: "Reputation given for turning it in.",
  n: 5,
  cols: ["RewRepFaction", "RewRepValue"],
  used: 2,
  full: "A quest gives reputation with at most 5 factions",
  columns: [
    { heading: "Faction", help: "The faction.", fill: true },
    { heading: "Gives", help: "How much reputation (negative takes it away)." },
  ],
};

export function Xp({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const s = R.stepOf(n.rewards, int(r, "QuestLevel"), int(r, "RewXP"));
  return (
    <span className="row wrap">
      {`${int(r, "RewXP")} XP`}
      {s !== null ? <span className="weak">{`from its importance: ${R.stepName(s)}`}</span> : <span className="amber">Unusual</span>}
    </span>
  );
}

export function MaxLevelMoney({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const [level, stored] = [int(r, "QuestLevel"), int(r, "RewMoneyMaxLevel")];
  const s = R.stepOf(n.rewards, level, int(r, "RewXP"));
  const table = s === null ? null : R.maxLevelMoney(n.rewards, level, s);
  return (
    <span className="row wrap">
      {moneyText(stored)}
      {table !== null && table !== stored && (
        <span className="amber" title={`Blizzard's amount for this step is ${moneyText(table)}; kept as it is`}>
          Unusual
        </span>
      )}
    </span>
  );
}

/** The money reward as gold, silver and copper, with Suggest for what Blizzard's quests of
 *  the level usually gave (its hover: the amount, and how often quests like this gave money). */
export function RewardMoney({ c, n }: { c: C; n: Names }) {
  const r = row(c);
  if (!r) return null;
  const t = n.rewards;
  const [level, m] = [int(r, "QuestLevel"), int(r, "RewOrReqMoney")];
  // The same column holds money to pay: say so rather than offer a box over it.
  if (m < 0) return <span className="weak">{`None: the player pays ${moneyText(-m)} (Objectives › Other › Pay money)`}</span>;
  const usual = R.suggestedMoney(t, level);
  const l = R.like(t, R.shapeOf(r, rows(c.rec, TRIGGERS).length > 0, n.ledTo.has(c.loaded.id)));
  const gave = `Blizzard gave money in ${Math.floor((l.money * 100) / Math.max(1, l.quests))}% of ${l.what}`;
  const hover =
    usual === null
      ? `Blizzard has no usual amount for level ${level}`
      : usual === m
        ? `It has what Blizzard's level ${level} quests usually gave: ${moneyText(usual)}`
        : `${moneyText(usual)}: what Blizzard's level ${level} quests usually gave, when they gave money. ${gave}`;
  return (
    <span className="row wrap">
      <MoneyBox value={m} max={range(c, "RewOrReqMoney")[1]} onChange={(v) => setRow(c, (x) => setInt(x, "RewOrReqMoney", v))} />
      <button className="small" disabled={usual === null || usual === m} title={hover} onClick={() => usual !== null && setRow(c, (x) => setInt(x, "RewOrReqMoney", usual))}>
        Suggest
      </button>
    </span>
  );
}
