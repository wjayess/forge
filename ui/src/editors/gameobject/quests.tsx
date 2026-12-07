// The gameobject editor's Quests tab: what makes a "Quest only" object usable, and the
// quests it starts and ends.

import { int, text } from "../../data/record";
import { openRecord, QuestLines, type QuestLine } from "../../editor/links";
import { EditMark } from "../../kit/basics";
import { C, Names, row, State } from "./shared";

/** What makes a "Quest only" object usable for a player, as the server decides it
 *  (`GameObject::ActivateToQuest`), or a warning when nothing does. */
export function QuestOnly({ c, n, st }: { c: C; n: Names; st: State }) {
  const r = row(c);
  if (!r) return null;
  const t = int(r, "type");
  const quest = (id: number) => (st.quests.name(id) ? `${st.quests.name(id)} (${id})` : `quest ${id}`);
  if (![2, 3, 5, 8, 10].includes(t)) {
    return <div className="amber">{`The server never makes a ${n.typeName(t).toLowerCase()} usable for a quest: only a script can.`}</div>;
  }
  const why: string[] = [];
  let drops: [number, string][] = [];
  if (t === 3) {
    const needs = int(r, "data8");
    if (needs > 0) why.push(`on ${quest(needs)} (its Needs quest)`);
    const loot = int(r, "data1");
    if (loot > 0) {
      const items = c.loaded.quest_use.loot[loot];
      if (items) {
        why.push(...items.map(([i, nm]) => `${nm} (${i}), a quest drop in its loot`));
        drops = items;
      } else why.push(`a quest drop in loot table ${loot}, if it has one (checked when it's saved)`);
    }
  }
  if (t === 2 && (c.loaded.starts.length > 0 || c.loaded.ends.length > 0)) why.push("to take or turn in its quests");
  why.push(...c.loaded.quest_use.objective_of.map((id) => `for ${quest(id)}'s objective`));
  if (why.length === 0) {
    const script = text(r, "script_name").trim() !== "";
    return <div className="amber">{script ? "Nothing makes it usable: no player can use it, unless its script does." : "Nothing makes it usable: no player can use it."}</div>;
  }
  return (
    <>
      <div className="weak">{`Usable by players who need it: ${why.join("; ")}`}</div>
      {drops.length > 0 && (
        <span className="row wrap">
          {drops.map(([i, nm]) => (
            <span key={i} className="row nowrap">
              {nm}
              <EditMark hover="Open it in the item editor" onClick={() => openRecord(c, "items", i)} />
            </span>
          ))}
        </span>
      )}
    </>
  );
}

/** Quests: the quests it starts, ends or is an objective of. */
export function Quests({ c, st }: { c: C; st: State }) {
  const { starts, ends, objective_of } = c.loaded;
  const lines: QuestLine[] = [
    ...starts.map((quest) => ({ label: "Starts", help: "A quest players pick up by using this object.", quest })),
    ...ends.map((quest) => ({ label: "Ends", help: "A quest players turn in at this object.", quest })),
    ...objective_of.map(([quest, , how]) =>
      how === "Spell cast"
        ? { label: "Spell cast objective", help: "A quest asks players to cast a spell on this object (one of the quest's Kill or use objectives, with a spell). Changed in the quest editor: ✏ opens it on General.", quest, fresh: true }
        : { label: "Use objective", help: "A quest asks players to use this object (one of the quest's Kill or use objectives). Changed in the quest editor: ✏ opens it on General.", quest, fresh: true },
    ),
  ];
  return <QuestLines lines={lines} quests={st.quests} c={c} empty="No quest starts, ends or needs it." />;
}
