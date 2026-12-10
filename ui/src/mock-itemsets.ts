// The item set editor's part of the stand-in for forge (mock.ts): two made-up sets of the
// stand-in's items, and how they're read, saved, made and deleted. Only reached outside forge.

type Cell = null | { u: number } | { s: string };
type WRow = [string, Cell][];

const PIECES = 17;
const BONUSES = 8;
const TABLE = "dbc:ItemSet";

/** A set's row: its id and name, then `Item1`…, `Spell1`… and `Threshold1`…. */
function setRow(id: number, name: string, pieces: number[], bonuses: [pieces: number, spell: number][], skill: [number, number] = [0, 0]): WRow {
  const r: WRow = [["ID", { u: id }], ["Name0", { s: name }]];
  for (let k = 1; k <= 7; k++) r.push([`Name${k}`, { s: "" }]);
  r.push(["NameFlags", { u: 4128894 }]);
  for (let k = 1; k <= PIECES; k++) r.push([`Item${k}`, { u: pieces[k - 1] ?? 0 }]);
  for (let k = 1; k <= BONUSES; k++) r.push([`Spell${k}`, { u: bonuses[k - 1]?.[1] ?? 0 }]);
  for (let k = 1; k <= BONUSES; k++) r.push([`Threshold${k}`, { u: bonuses[k - 1]?.[0] ?? 0 }]);
  r.push(["RequiredSkill", { u: skill[0] }], ["RequiredSkillRank", { u: skill[1] }]);
  return r;
}

/** The stand-in's items as a piece needs them: entry, name, quality, worn in, its set. */
const ITEMS: [number, string, number, number, number][] = [
  [2209, "Kris", 2, 13, 1],
  [5523, "Small Barnacled Clam", 1, 0, 0],
  [10399, "Blackened Defias Armor", 2, 5, 1],
  [10401, "Blackened Defias Gloves", 2, 10, 0],
];

const sets = new Map<number, WRow>([
  // Stored out of order, as many of the game's are: the editor lists them by piece count.
  [1, setRow(1, "Defias Leather", [10399, 2209], [[3, 9417], [2, 133]])],
  [2, setRow(2, "Engineer's Kit", [], [], [202, 225])],
]);
const cell = (r: WRow, col: string) => r.find((c) => c[0] === col)?.[1];
const nameOf = (r: WRow) => (cell(r, "Name0") as { s: string }).s;
const piecesOf = (r: WRow) => r.filter(([c, v]) => /^Item\d+$/.test(c) && (v as { u: number }).u !== 0).length;

function load(id: number) {
  const r = sets.get(id);
  if (!r) throw new Error(`there is no item set ${id}`);
  return { id, record: { parts: [{ table: TABLE, rows: [r] }], defaults: [[TABLE, setRow(0, "", [], [])]], limits: [] } };
}

const catalog = () => ({
  sets: [...sets].map(([id, r]) => [id, nameOf(r), piecesOf(r)]),
  items: ITEMS,
  qualities: [[1, "Common", "#ffffff"], [2, "Uncommon", "#1eff00"], [3, "Rare", "#0070dd"]],
  slots: [[0, "Not equipped"], [5, "Chest"], [10, "Hands"], [13, "One-hand"]],
  shown_worn: [5, 10, 13],
  pieces: PIECES,
  bonuses: BONUSES,
});

export const ITEMSET_TOPICS: Record<string, () => unknown> = { "itemset.catalog": catalog };

/** The calls the item set editor makes; `changed` says the list changed. */
export function itemSetCall(fn: string, args: any, changed: () => void): { value: unknown } | null {
  switch (fn) {
    case "itemset.load":
      return { value: load(args.id) };
    case "itemset.save":
      sets.set(args.id, args.record.parts.find((p: any) => p.table === TABLE).rows[0]);
      console.info("forge (mock) history:", args.label);
      changed();
      return { value: { saved: true, record: load(args.id) } };
    case "itemset.next_id":
      return { value: Math.max(...sets.keys()) + 1 };
    case "itemset.add": {
      const id = Math.max(...sets.keys()) + 1;
      sets.set(id, setRow(id, String(args.name).trim(), args.piece ? [args.piece] : [], []));
      console.info("forge (mock) history:", `Add item set ${args.name} (${id})`);
      changed();
      return { value: id };
    }
    case "itemset.plan_delete": {
      const r = sets.get(args.id)!;
      const pieces = ITEMS.filter(([, , , , set]) => set === args.id);
      return {
        value: {
          entry: args.id,
          name: nameOf(r),
          spawns: 0,
          blockers: [],
          fixable: pieces.map(([entry, name]) => `Item ${name} (${entry}), Set: this link will be cleared.`),
          always: ["its row of the client's set table"],
          notes: [],
          lists: [],
          quests: [],
        },
      };
    }
    case "itemset.delete":
      sets.delete(args.id);
      changed();
      return { value: true };
    case "itemset.preview":
      return { value: null };
  }
  return null;
}
