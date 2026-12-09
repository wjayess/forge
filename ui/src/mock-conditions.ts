// The stand-in's conditions (mock.ts): a few checks, a few of VMaNGOS' types (forge sends them
// all: src/records/conditions/types.rs), and who names each.

type Cell = null | { i: number } | { u: number };
type WRow = [string, Cell][];
type Check = [number, number, number, number, number, number];

const SUB = "A condition it combines; 0 = none.";
const TYPES = [
  [-3, "Logic", "Not", "The opposite of another condition.", "Not: {1}", "{1}", [["value1", "condition", "condition", "The condition reversed."]]],
  [-2, "Logic", "Any of", "Holds when at least one of the conditions it combines holds.", "Any of: {any}", "None of: {any}", [["value1", "condition", "condition", SUB], ["value2", "or", "condition", SUB], ["value3", "or", "condition", SUB], ["value4", "or", "condition", SUB]]],
  [-1, "Logic", "All of", "Holds only when every condition it combines holds.", "All of: {any}", "Not all of: {any}", [["value1", "condition", "condition", SUB], ["value2", "and", "condition", SUB], ["value3", "and", "condition", SUB], ["value4", "and", "condition", SUB]]],
  [0, "Other", "Always", "Always holds (for the server's own use).", "Always", "Never", []],
  [2, "Items", "Carries an item", "The player has the item in their bags (not the bank).", "Carries {2} × {1}", "Doesn't carry {2} × {1}", [["value1", "item", "item", "The item."], ["value2", "count", "num", "How many at least."]]],
  [5, "Player", "Reputation at least", "The player's standing with a faction is this rank or better.", "Is at least {2} with {1}", "Is below {2} with {1}", [["value1", "faction", "faction", "The faction."], ["value2", "rank", "choice:rank", "The rank."]]],
  [8, "Quests", "Has done a quest", "The player has turned the quest in.", "Has turned in {1}", "Hasn't turned in {1}", [["value1", "quest", "quest", "The quest."]]],
  [14, "Player", "Race and class", "The player is one of the races and one of the classes.", "Is {1} and {2}", "Isn't {1} and {2}", [["value1", "races", "flags:races", "The races; none = any."], ["value2", "classes", "flags:classes", "The classes; none = any."]]],
  [15, "Player", "Level", "The target's level compared with a number.", "Is level {2} {1}", "Isn't level {2} {1}", [["value1", "level", "num", "The level."], ["value2", "compared", "choice:compare", "Exactly, at least or at most."]]],
];
const OPTIONS = {
  compare: [[0, "exactly"], [1, "at least"], [2, "at most"]],
  rank: [[0, "Hated"], [3, "Neutral"], [4, "Friendly"], [5, "Honored"], [6, "Revered"], [7, "Exalted"]],
};

const checks = new Map<number, Check>([
  [5, [15, 10, 1, 0, 0, 0]],
  [6, [8, 176, 0, 0, 0, 0]],
  [7, [5, 72, 4, 0, 0, 0]],
  [8, [-1, 6, 7, 0, 0, 0]],
  [9, [8, 176, 0, 0, 0, 1]],
  [10, [-3, 7, 0, 0, 0, 0]],
]);
const USERS: Record<number, [string, number, string][]> = {
  5: [["creature", 448, "AI event: Hogger (448)"]],
  6: [["creature", 448, "Kill loot (item 2209): Hogger (448)"], ["condition", 8, "Part of condition 8"]],
  7: [["condition", 8, "Part of condition 8"]],
};
const COLUMNS = ["type", "value1", "value2", "value3", "value4", "flags"];
const row = (id: number, c: Check): WRow => [["condition_entry", { u: id }], ...COLUMNS.map((col, k): [string, Cell] => [col, { i: c[k] }])];
const checkOf = (r: WRow): Check => COLUMNS.map((col) => (r.find(([c]) => c === col)?.[1] as { i: number } | undefined)?.i ?? 0) as Check;
const sameAs = (c: Check, not: number) => [...checks].find(([id, x]) => id !== not && x.join() === c.join())?.[0];
const next = () => Math.max(0, ...checks.keys()) + 1;

const read = (id: number) => {
  const c = checks.get(id);
  if (!c) throw new Error(`there is no condition ${id}`);
  return { id, users: USERS[id] ?? [], record: { parts: [{ table: "conditions", rows: [row(id, c)] }], defaults: [["conditions", row(0, [0, 0, 0, 0, 0, 0])]], limits: [] } };
};

export const conditionCatalog = () => ({ rows: [...checks].map(([id, c]) => [id, ...c]), groups: ["Player", "Quests", "Items", "Places", "Creatures and objects", "Instances and map events", "Logic", "Other"], types: TYPES, options: OPTIONS });

/** The calls the Conditions window makes; `changed`: the list changed. */
export function conditionCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  switch (fn) {
    case "condition.load":
      return { value: read(args.id) };
    case "condition.save": {
      const c = checkOf(args.record.parts[0].rows[0]);
      const how = args.how ?? { kind: "all" };
      console.info("forge (mock) history:", args.label, how);
      if (how.kind === "use") return { value: { saved: true, record: read(how.other) } };
      const other = sameAs(c, how.kind === "just_for" ? 0 : args.id);
      if (other !== undefined) throw new Error(`condition ${other} already checks exactly this: use it instead`);
      const id = how.kind === "just_for" ? next() : args.id;
      checks.set(id, c);
      changed();
      return { value: { saved: true, record: read(id) } };
    }
    case "condition.next_id":
      return { value: next() };
    case "condition.add": {
      const other = sameAs(args.check, 0);
      if (other !== undefined) throw new Error(`condition ${other} already checks exactly this: use it instead`);
      const id = next();
      checks.set(id, args.check);
      changed();
      return { value: id };
    }
    case "condition.plan_delete": {
      const users = USERS[args.id] ?? [];
      return { value: { entry: args.id, name: `condition ${args.id}`, spawns: 0, blockers: users.map(([, , line]) => `${line}.`), fixable: [], always: ["its row (1 row)"], notes: [], lists: [], quests: [] } };
    }
    case "condition.delete":
      checks.delete(args.id);
      changed();
      return { value: { kept: [] } };
  }
  return null;
}

export const CONDITION_TOPICS: Record<string, () => unknown> = { "condition.catalog": conditionCatalog };
