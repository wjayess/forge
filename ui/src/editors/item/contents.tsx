// The item editor's Contents and Comes from tabs: what opening and disenchanting it give
// (edited in place), and where it comes from (read only).

import { int, Row, setInt, text } from "../../data/record";
import { openRecord } from "../../editor/links";
import { EditMark } from "../../kit/basics";
import { MoneyBox } from "../../kit/boxes";
import { FieldRow } from "../../kit/layout";
import { Host, listTitle, rowCount } from "../../lists/attached";
import { LootBox } from "../../lists/loot";
import { LockBox } from "../../lists/lock";
import { C, Names, row, setRow, State, T } from "./shared";

function host(c: C, n: Names, st: State): Host {
  return {
    c,
    me: { kind: "item", id: c.loaded.id },
    name: text(row(c) ?? {}, "name") || `item ${c.loaded.id}`,
    noun: "item",
    items: n.items,
    listNames: st.listNames,
  };
}

export function Contents({ c, n, st }: { c: C; n: Names; st: State }) {
  const ref = c.rowOf(T);
  if (!ref) return null;
  const r = ref.row;
  const h = host(c, n, st);
  const set = (fn: (r: Row) => void) => setRow(c, fn);
  const money = (col: string) => (
    <MoneyBox value={int(r, col)} max={c.loaded.record.limits[`${T}.${col}`]?.[1]} onChange={(v) => set((x) => setInt(x, col, v))} />
  );
  const openable = (int(r, "flags") & 0x4) !== 0 || int(r, "lock_id") !== 0;
  const gives = rowCount(c, "item_loot") > 0 || int(r, "max_money_loot") > 0;
  return (
    <>
      <div className="grid">
        <FieldRow name="Money inside" help="Money a player finds when opening it, picked at random between the two amounts. 0 = none.">
          <span className="row wrap">
            {money("min_money_loot")}
            to
            <MoneyBox
              value={int(r, "max_money_loot")}
              max={c.loaded.record.limits[`${T}.max_money_loot`]?.[1]}
              onChange={(v) => set((x) => setInt(x, "max_money_loot", Math.max(v, int(x, "min_money_loot"))))}
            />
          </span>
        </FieldRow>
      </div>
      <LockBox
        c={c}
        me={h.me}
        name={h.name}
        row={r}
        column="lock_id"
        setColumn={(id) => set((x) => setInt(x, "lock_id", id))}
        types={st.locks.types}
        locks={st.locks.locks}
        items={n.items}
        help="A lock (Lock.dbc) players must open before they can loot it: any one of its ways opens it. A key item: carrying it. A lock type (Lockpicking, Herbalism, Mining, Open…): the player's skill for it must be at least the value (0 = anyone with the skill). At most 8 ways. Custom = a lock only it uses (empty = no lock); Shared… = a lock other items or objects use too (a change asks whether it's for all of them)."
      />
      <LootBox
        h={h}
        kind="item_loot"
        column="entry"
        title="Opens into"
        help={'What a player gets when opening it (item_loot_template, kept under the item\'s own id): a bag of goodies, a lockbox, a clam. It needs "Can be opened" (General › Flags) or a lock.'}
        row={r}
        setColumn={() => {}}
      />
      {gives && !openable && (
        <div className="row">
          <span className="amber">Players can't open it.</span>
          <button className="small" title="The flag that lets players right-click it open (General › Flags)" onClick={() => set((x) => setInt(x, "flags", int(x, "flags") | 0x4))}>
            Turn on "Can be opened"
          </button>
        </div>
      )}
      <LootBox
        h={h}
        kind="disenchant"
        column="disenchant_id"
        title="Disenchants into"
        help="What disenchanting it gives (disenchant_loot_template). Usually shared by every item of a quality and level band. Custom = its own table; Shared… = one other items use too. 0 = it can't be disenchanted."
        row={r}
        setColumn={(id) => set((x) => setInt(x, "disenchant_id", id))}
      />
    </>
  );
}

const SOURCE_HELP: Record<string, string> = {
  "Dropped by": "Creatures whose kill loot holds it (not counting shared drop lists, which have their own line). Click one to open it.",
  "Pickpocketed from": "Creatures a rogue can pickpocket it from. Click one to open it.",
  "Skinned from": "Creatures that give it when skinned (or mined, herbed or engineered). Click one to open it.",
  "Found in": "Objects (chests, nodes, fishing pools …) whose loot holds it. Click one to open it.",
  Inside: "Items that give it when opened. Click one to open it.",
  "Sold by": "Vendors that sell it, from their own lists. Click one to open it.",
  "Quest reward": "Quests that always give it as a reward. Click one to open it.",
  "Quest reward (choice)": "Quests that offer it as one of the rewards to choose from. Click one to open it.",
  "Collect objective": "Quests that ask the player to bring it (one of the quest's Collect objectives). ✏ opens the quest on General.",
  "Carried for": "Quests that hand it to the player for an objective (a Kill or use objective's source item, used up by it). ✏ opens the quest on General.",
  "Given by quest": "Quests that hand it to the player when accepted. Click one to open it.",
};

export function ComesFrom({ c, st }: { c: C; st: State }) {
  const s = c.loaded.sources;
  const SHOWN = 8;
  const empty =
    !s.creatures.length && !s.objects.length && !s.containers.length && !s.shared_lists.length && !s.vendors.length && !s.quests.length && !c.loaded.objective_of.length;
  if (empty) return <div className="weak">Nothing drops, sells, rewards or needs it.</div>;
  const line = (label: string, entries: [string, () => void][], more: boolean) => {
    if (entries.length === 0) return null;
    const rest = entries.slice(SHOWN);
    return (
      <FieldRow key={label} name={label} help={SOURCE_HELP[label]}>
        <span className="row wrap">
          {entries.slice(0, SHOWN).map(([t, go], i) => (
            <span key={i} className="row nowrap">
              {t}
              <EditMark hover="Open it in its editor" onClick={go} />
            </span>
          ))}
          {(rest.length > 0 || more) && (
            <span title={rest.slice(0, 40).map(([t]) => t).join("\n")}>{more ? `and ${rest.length}+ more` : `and ${rest.length} more`}</span>
          )}
        </span>
      </FieldRow>
    );
  };
  const creatures = (how: string) => s.creatures.filter((x) => x[2] === how).map(([e, n]): [string, () => void] => [`${n} (${e})`, () => openRecord(c, "creatures", e)]);
  const quests = (how: string) => s.quests.filter((x) => x[2] === how).map(([e, n]): [string, () => void] => [`${n} (${e})`, () => openRecord(c, "quests", e)]);
  const objectives = (how: string) =>
    c.loaded.objective_of.filter((x) => x[2] === how).map(([e, n]): [string, () => void] => [`${n || "(untitled)"} (${e})`, () => openRecord(c, "quests", e, { fresh: true })]);
  const more = (k: string) => s.more.includes(k);
  return (
    <div className="grid">
      {line("Dropped by", creatures("drop"), more("creatures"))}
      {line("Pickpocketed from", creatures("pickpocket"), more("creatures"))}
      {line("Skinned from", creatures("skinning"), more("creatures"))}
      {line("Found in", s.objects.map(([e, n]) => [`${n} (object ${e})`, () => openRecord(c, "gameobjects", e)]), more("objects"))}
      {line("Inside", s.containers.map(([e, n]) => [`${n} (${e})`, () => c.open(e)]), more("items"))}
      {line("Sold by", s.vendors.map(([e, n]) => [`${n} (${e})`, () => openRecord(c, "creatures", e)]), more("vendors"))}
      {line("Quest reward", quests("reward"), more("quests"))}
      {line("Quest reward (choice)", quests("choice of reward"), more("quests"))}
      {line("Collect objective", objectives("Collect"), false)}
      {line("Carried for", objectives("Carry"), false)}
      {line("Given by quest", quests("given at the start"), more("quests"))}
      {s.shared_lists.length > 0 && (
        <FieldRow
          name="In shared drop lists"
          help="Shared drop lists holding it: whoever rolls one of these lists can drop it. A loot table's row opens one in place."
        >
          <span className="row wrap">
            {s.shared_lists.slice(0, SHOWN).map((id) => (
              <span key={id}>{listTitle(st.listNames, "reference", id)}</span>
            ))}
            {s.shared_lists.length > SHOWN && <span>and {s.shared_lists.length - SHOWN} more</span>}
          </span>
        </FieldRow>
      )}
    </div>
  );
}
